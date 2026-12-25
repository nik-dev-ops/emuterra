//! The directory cache: the listings a fast file manager does not ask the server
//! for twice.
//!
//! *"A fast file manager must not wait on the network"*. The cache is what makes
//! that true — a listing is fetched once and answered from memory until it grows
//! old, and a **write** erases the listing it changed, because a cache that
//! serves a stale listing after the program itself changed the directory is
//! worse than no cache at all.
//!
//! Four rules are in here, and each of them is a decision rather than an
//! arithmetic.
//!
//! * **The key is `(session, path bytes)`.** The session is part of the key
//!   because two sessions are two servers: the listing of `/etc` on `web-1` and
//!   the listing of `/etc` on `db-1` are different facts, and a cache that
//!   merged them would show one server's directory in the other server's pane.
//!   The path is **bytes** and not a `String`, so a name that is not valid UTF-8
//!   is a name the cache can hold.
//! * **The time is an argument.** `get(key, now)` and `put(key, listing, now)`
//!   are handed the time; the cache never reads the clock. A test drives ten
//!   simulated seconds in a millisecond, and an expiry is a fact that can be
//!   checked exactly instead of waited for.
//! * **A TTL of zero means "until invalidated"**, because the schema says so
//!   for `transfer.dir_cache_ttl_ms` ("0 = until invalidation"). The
//!   **negative** TTL of zero means the opposite — *the negative answer is not
//!   stored at all* — and the difference is deliberate: a listing is invalidated
//!   by a write the program knows about, while "this path does not exist" has
//!   no such event, and a negative answer kept for ever is a lie about a path
//!   that may come back at any moment.
//! * **A write invalidates the entry *and its parent*.** A file written in
//!   `/var/log` changes the listing of `/var/log` **and** the listing of the
//!   file itself, and the second one is the half that is easy to forget: the
//!   panel shows the file's size, and a cached size is a wrong size.
//!
//! The cache is **strict or not**: `transfer.cache_strict` says "always stat
//! the server", which is what a person wants after editing a file with `vi`.
//! In strict mode the cache holds **nothing** — a cache that is never read is
//! a leak, and a leak that grows with every listing is the worst kind.
//!
//! The listing itself is cut at `transfer.file_list_limit` (a directory of a
//! million entries is a denial of service on the wire and on the screen), and
//! the cut **says so**: a listing that was cut carries the number of rows it
//! really had, because a pane that shows 200 000 of 900 000 entries and does
//! not say that is a pane that lies.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_session::Settings;

/// The key of a cache entry: **a session and a path in that session**.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DirKey {
    session: u64,
    path: Vec<u8>,
}

impl DirKey {
    /// The key of `path` in `session`.
    pub fn new(session: u64, path: impl AsRef<[u8]>) -> Self {
        Self {
            session,
            path: path.as_ref().to_vec(),
        }
    }

    /// The session this key belongs to.
    pub fn session(&self) -> u64 {
        self.session
    }

    /// The path, as **bytes**.
    pub fn path(&self) -> &[u8] {
        &self.path
    }

    /// The same session and another path.
    pub fn with_path(&self, path: impl AsRef<[u8]>) -> Self {
        Self::new(self.session, path)
    }
}

/// What kind of thing a listing's entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// A regular file.
    File,
    /// A directory.
    Directory,
    /// A symbolic link.
    Symlink,
    /// Something else (a socket, a device, a fifo).
    Other,
}

/// One child of a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    /// The name, as **bytes**.
    pub name: Vec<u8>,
    /// What kind of thing it is.
    pub kind: EntryKind,
    /// The size in bytes; `0` when the attributes are not known yet.
    pub size: u64,
    /// The modification time in **seconds** since the epoch — SFTP v3 carries
    /// whole seconds, and a nanosecond mtime would be a number no server can
    /// answer with.
    pub mtime: i64,
    /// Whether the size and the mtime are known, or are the default because
    /// the server has not sent the attributes yet.
    pub attrs_known: bool,
}

impl DirEntry {
    /// An entry of `kind` whose attributes are **not known yet**.
    pub fn new(name: impl AsRef<[u8]>, kind: EntryKind) -> Self {
        Self {
            name: name.as_ref().to_vec(),
            kind,
            size: 0,
            mtime: 0,
            attrs_known: false,
        }
    }

    /// The same entry, with the attributes the server sent.
    pub fn with_attrs(mut self, size: u64, mtime: i64) -> Self {
        self.size = size;
        self.mtime = mtime;
        self.attrs_known = true;
        self
    }
}

/// The filesystem's own numbers, as `statvfs` reports them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatVfs {
    /// The size of one block, in bytes.
    pub block_size: u64,
    /// The blocks of the filesystem, in total.
    pub blocks: u64,
    /// The blocks that are free.
    pub blocks_free: u64,
    /// The blocks that are free **and** available to an unprivileged user.
    pub blocks_available: u64,
}

/// The children of one directory, and the filesystem's numbers beside them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    /// The children, in the order the server sent them.
    pub entries: Vec<DirEntry>,
    /// The filesystem's numbers, when the server sent them.
    pub statvfs: Option<StatVfs>,
    /// Whether the listing was **cut** at the list limit.
    pub truncated: bool,
    /// How many children the listing really had, before the cut.
    pub total_entries: usize,
}

impl Listing {
    /// A listing of `entries`, with the attributes the server sent.
    pub fn new(entries: Vec<DirEntry>) -> Self {
        let total = entries.len();
        Self {
            entries,
            statvfs: None,
            truncated: false,
            total_entries: total,
        }
    }

    /// The same listing, with the filesystem's numbers.
    pub fn with_statvfs(mut self, statvfs: StatVfs) -> Self {
        self.statvfs = Some(statvfs);
        self
    }

    /// The listing cut at `limit` rows, and it says so when it was cut.
    ///
    /// A limit of **zero** means no limit (`transfer.file_list_limit`'s schema
    /// says "0 = none"), and a listing shorter than the limit is not cut and
    /// does not claim to be.
    pub fn cut_to(&self, limit: u64) -> Listing {
        if limit == 0 || self.entries.len() as u64 <= limit {
            let mut whole = self.clone();
            whole.total_entries = self.entries.len();
            whole.truncated = false;
            return whole;
        }
        let limit = limit as usize;
        let mut cut = self.clone();
        cut.entries.truncate(limit);
        cut.total_entries = self.entries.len();
        cut.truncated = true;
        cut
    }
}

/// What the cache answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheAnswer {
    /// The listing is cached and still fresh.
    Hit(Arc<Listing>),
    /// The path is known **not to exist** (the negative cache).
    Missing,
    /// The cache has nothing to say: either it never held the key, or the
    /// entry has expired.
    Miss,
}

impl CacheAnswer {
    /// Whether the answer is a cached listing.
    pub fn is_hit(&self) -> bool {
        matches!(self, CacheAnswer::Hit(_))
    }

    /// The cached listing, if there is one.
    pub fn listing(&self) -> Option<&Arc<Listing>> {
        match self {
            CacheAnswer::Hit(listing) => Some(listing),
            _ => None,
        }
    }
}

/// One cached entry.
#[derive(Debug)]
struct Cached {
    /// The listing, or `None` for a negative entry ("this does not exist").
    listing: Option<Arc<Listing>>,
    /// When the entry was written.
    stored_at: Instant,
    /// The recency counter: the larger the number, the more recently used.
    used: u64,
}

/// The cache's own state.
#[derive(Debug, Default)]
struct Inner {
    entries: HashMap<DirKey, Cached>,
    /// The recency counter, handed out to every write and every read.
    clock: u64,
}

impl Inner {
    /// The next recency number.
    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }
}

/// The directory cache: an LRU of listings with a TTL and a negative cache.
#[derive(Debug)]
pub struct DirCache {
    /// How many entries the cache holds at most.
    capacity: usize,
    /// How long a listing stays fresh; zero means "until invalidated".
    ttl: Duration,
    /// How long a negative answer stays; zero means "not stored at all".
    negative_ttl: Duration,
    /// Whether the cache is asked at all (`transfer.cache_strict`).
    strict: bool,
    /// The row limit of one listing; zero means no limit.
    list_limit: u64,
    inner: Mutex<Inner>,
}

impl DirCache {
    /// A cache of `capacity` entries, whose listings live `ttl`, whose negative
    /// answers live `negative_ttl`, and which is `strict` or not.
    ///
    /// A capacity of **zero** caches nothing: the entries are dropped as soon
    /// as they are written, and a cache of no entries is a cache that is off.
    pub fn new(capacity: usize, ttl: Duration, negative_ttl: Duration, strict: bool) -> Self {
        Self {
            capacity,
            ttl,
            negative_ttl,
            strict,
            list_limit: 0,
            inner: Mutex::new(Inner::default()),
        }
    }

    /// The same cache, with the row limit of one listing.
    pub fn with_list_limit(mut self, limit: u64) -> Self {
        self.list_limit = limit;
        self
    }

    /// The cache the settings describe.
    ///
    /// The five numbers are the schema's own: `transfer.dir_cache_entries`,
    /// `transfer.dir_cache_ttl_ms`, `transfer.cache_negative_ttl_ms`,
    /// `transfer.cache_strict` and `transfer.file_list_limit`. A key that is
    /// absent falls back to the schema's default, so this crate holds no
    /// second copy of a default that could drift away from the schema's.
    pub fn from_settings(settings: &Settings) -> Self {
        let read = DirCacheSettings::from_settings(settings);
        Self::new(read.entries, read.ttl, read.negative_ttl, read.strict)
            .with_list_limit(read.file_list_limit)
    }

    /// How many entries the cache holds at most.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Whether the cache is asked at all.
    pub fn is_strict(&self) -> bool {
        self.strict
    }

    /// How many entries the cache holds right now.
    pub fn len(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .entries
            .len()
    }

    /// Whether the cache holds nothing.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The answer the cache has for `key` at `now`.
    ///
    /// A **hit** is a listing that is still fresh; a **miss** is everything
    /// else — an unknown key, an expired listing, an expired negative answer.
    /// The cache never reads the clock: `now` is the time of the call.
    pub fn get(&self, key: &DirKey, now: Instant) -> CacheAnswer {
        if self.strict {
            // Strict means "always stat the server" — the cache is not asked.
            return CacheAnswer::Miss;
        }
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let expired = match inner.entries.get(key) {
            None => return CacheAnswer::Miss,
            Some(cached) => {
                let ttl = if cached.listing.is_some() {
                    self.ttl
                } else {
                    self.negative_ttl
                };
                // A TTL of zero never expires (the listing) — and a negative
                // TTL of zero is never stored at all, so it cannot be read
                // here.
                ttl > Duration::ZERO && now.saturating_duration_since(cached.stored_at) >= ttl
            }
        };
        if expired {
            inner.entries.remove(key);
            return CacheAnswer::Miss;
        }
        let counter = inner.tick();
        let cached = inner
            .entries
            .get_mut(key)
            .expect("the entry was there a moment ago");
        cached.used = counter;
        match &cached.listing {
            Some(listing) => CacheAnswer::Hit(Arc::clone(listing)),
            None => CacheAnswer::Missing,
        }
    }

    /// Writes a listing into the cache, at `now`.
    ///
    /// The listing is cut at the cache's list limit, and the cut is recorded
    /// in the listing itself. In strict mode nothing is written: a cache that
    /// is never read is a leak.
    pub fn put(&self, key: &DirKey, listing: Listing, now: Instant) {
        if self.strict || self.capacity == 0 {
            return;
        }
        let listing = Arc::new(listing.cut_to(self.list_limit));
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let counter = inner.tick();
        inner.entries.insert(
            key.clone(),
            Cached {
                listing: Some(listing),
                stored_at: now,
                used: counter,
            },
        );
        self.evict(&mut inner);
    }

    /// Writes the answer "this path does not exist" into the cache, at `now`.
    ///
    /// A negative TTL of **zero** stores nothing.
    pub fn put_missing(&self, key: &DirKey, now: Instant) {
        if self.strict || self.capacity == 0 || self.negative_ttl == Duration::ZERO {
            return;
        }
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let counter = inner.tick();
        inner.entries.insert(
            key.clone(),
            Cached {
                listing: None,
                stored_at: now,
                used: counter,
            },
        );
        self.evict(&mut inner);
    }

    /// Erases the entry of `key` **and the entry of its parent**.
    ///
    /// The two are erased because a write in a directory changes the
    /// directory's listing, and it changes the file's own entry (its size and
    /// its mtime). The parent is in the **same session**: a write on one
    /// server does not change another server's directory.
    ///
    /// Answers how many entries were erased.
    pub fn invalidate(&self, key: &DirKey) -> usize {
        if self.strict {
            return 0;
        }
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut erased = 0;
        if inner.entries.remove(key).is_some() {
            erased += 1;
        }
        if let Some(parent) = parent_of(key.path()) {
            let parent_key = key.with_path(parent);
            if inner.entries.remove(&parent_key).is_some() {
                erased += 1;
            }
        }
        erased
    }

    /// Erases the entry of `path` in `session`, and the entry of its parent.
    pub fn invalidate_path(&self, session: u64, path: impl AsRef<[u8]>) -> usize {
        self.invalidate(&DirKey::new(session, path))
    }

    /// Erases everything.
    pub fn clear(&self) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        inner.entries.clear();
    }

    /// Erases the least recently used entries until the cache is within its
    /// capacity.
    fn evict(&self, inner: &mut Inner) {
        while inner.entries.len() > self.capacity {
            let oldest = inner
                .entries
                .iter()
                .min_by_key(|(_, cached)| cached.used)
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => {
                    inner.entries.remove(&key);
                }
                None => break,
            }
        }
    }
}

/// The parent of a path, as **bytes**.
///
/// `/var/log` → `/var` · `/var` → `/` · `var/log` → `var` · `/` → nothing ·
/// `log` → nothing (a name without a directory has no parent to invalidate).
pub fn parent_of(path: &[u8]) -> Option<Vec<u8>> {
    let trimmed = {
        let mut end = path.len();
        while end > 0 && path[end - 1] == b'/' {
            end -= 1;
        }
        &path[..end]
    };
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.iter().rposition(|&b| b == b'/') {
        None => None,
        Some(0) => Some(vec![b'/']),
        Some(index) => Some(trimmed[..index].to_vec()),
    }
}

/// The directory a path is in, **always** a path: the root when there is no better answer.
///
/// This is the one rule the other crates share. It is [`parent_of`] with the
/// two cases that function answers "nothing" for turned into `/`, because a caller that
/// *browses* needs somewhere to go:
///
/// `/var/log` -> `/var` · `/var/log/` -> `/var` · `/var` -> `/` · `/` -> `/` ·
/// `srv` -> `/` · `` -> `/` · `.` -> `/` (the server's home has no parent this client can
/// name, and `/` is the nearest directory above everything).
pub fn parent_or_root(path: &[u8]) -> Vec<u8> {
    if path == b"." {
        return vec![b'/'];
    }
    parent_of(path).unwrap_or_else(|| vec![b'/'])
}

/// Splits `names` into batches of at most `batch` names.
///
/// A batch of **zero** is treated as a batch of one — a batch size of zero
/// has no answer, and the alternative (an endless loop) is a bug that shows
/// up somewhere else.
pub fn prefetch_batches<T: Clone>(names: &[T], batch: usize) -> Vec<Vec<T>> {
    let batch = batch.max(1);
    names.chunks(batch).map(|chunk| chunk.to_vec()).collect()
}

/// The eight keys of the directory cache, in the units the cache uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirCacheSettings {
    /// `transfer.dir_cache_entries` — how many entries the cache holds.
    pub entries: usize,
    /// `transfer.dir_cache_ttl_ms` — how long a listing stays fresh; zero
    /// means "until invalidated".
    pub ttl: Duration,
    /// `transfer.cache_negative_ttl_ms` — how long "does not exist" is
    /// cached; zero means it is not cached at all.
    pub negative_ttl: Duration,
    /// `transfer.cache_strict` — always stat the server.
    pub strict: bool,
    /// `transfer.prefetch` — fetch the children's metadata in the background.
    pub prefetch: bool,
    /// `transfer.prefetch_batch` — how many names one background batch holds.
    pub prefetch_batch: usize,
    /// `transfer.list_batch_size` — how many names one `readdir` batch holds.
    pub list_batch_size: usize,
    /// `transfer.file_list_limit` — the row limit of one directory; zero
    /// means no limit.
    pub file_list_limit: u64,
}

impl DirCacheSettings {
    /// Reads the eight keys out of the settings.
    ///
    /// A key that is **absent** falls back to the schema's own default, so
    /// this struct holds no second copy of a default that could drift away
    /// from the schema's.
    pub fn from_settings(settings: &Settings) -> Self {
        // Each read is its own statement, and **no read carries a literal
        // fallback**: the schema is the one place a default lives, and a
        // number written beside a read is a second copy of it. A value the
        // schema does not hold — a hand-edited file with a negative number —
        // reads as zero, and a capacity of zero is a cache that is off.
        let entries = usize::try_from(settings.int_or_default("transfer.dir_cache_entries"))
            .unwrap_or_default();
        let ttl = Duration::from_millis(unsigned(
            settings.int_or_default("transfer.dir_cache_ttl_ms"),
        ));
        let negative_ttl = Duration::from_millis(unsigned(
            settings.int_or_default("transfer.cache_negative_ttl_ms"),
        ));
        let strict = settings.bool_or_default("transfer.cache_strict");
        let prefetch = settings.bool_or_default("transfer.prefetch");
        // A batch size of zero has no answer, so it reads as one: a batch of
        // nothing is a request that asks the server for no names at all.
        let prefetch_batch = usize::try_from(settings.int_or_default("transfer.prefetch_batch"))
            .unwrap_or_default()
            .max(1);
        let list_batch_size = usize::try_from(settings.int_or_default("transfer.list_batch_size"))
            .unwrap_or_default()
            .max(1);
        let file_list_limit = unsigned(settings.int_or_default("transfer.file_list_limit"));
        Self {
            entries,
            ttl,
            negative_ttl,
            strict,
            prefetch,
            prefetch_batch,
            list_batch_size,
            file_list_limit,
        }
    }

    /// The cache these settings describe.
    pub fn cache(&self) -> DirCache {
        DirCache::new(self.entries, self.ttl, self.negative_ttl, self.strict)
            .with_list_limit(self.file_list_limit)
    }

    /// The names split into the background batches of `transfer.prefetch_batch`.
    pub fn prefetch_batches<T: Clone>(&self, names: &[T]) -> Vec<Vec<T>> {
        prefetch_batches(names, self.prefetch_batch)
    }

    /// The names split into the `readdir` batches of
    /// `transfer.list_batch_size`.
    pub fn listing_batches<T: Clone>(&self, names: &[T]) -> Vec<Vec<T>> {
        prefetch_batches(names, self.list_batch_size)
    }
}

/// Reads an integer setting and answers it as an unsigned number.
fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}
