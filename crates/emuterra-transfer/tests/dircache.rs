//! The directory cache.
//!
//! The claims here are one test each:
//! `the_least_recently_used_entry_is_evicted`, `an_entry_expires_after_its_ttl`,
//! `ttl_zero_lives_until_invalidated`, `a_negative_entry_expires_on_its_own_ttl`,
//! `strict_never_answers_from_the_cache`, `a_write_invalidates_the_parent_listing`,
//! `prefetch_batches_are_the_configured_size` and
//! `a_listing_is_cut_at_the_list_limit_and_says_so`.
//!
//! Two more are here because the module makes claims the plan does not name:
//! that the **session** is part of the key (two servers are two directories),
//! and that the eight keys are read from the schema.
//!
//! **No test waits.** The time is an argument, so an expiry is checked by
//! handing the cache a later `Instant` — not by sleeping.

use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_transfer::{
    prefetch_batches, CacheAnswer, DirCache, DirCacheSettings, DirEntry, DirKey, EntryKind, Listing,
};

/// A clock the test drives: a fixed origin and an offset.
fn at(millis: u64) -> Instant {
    Instant::now() + Duration::from_millis(millis)
}

/// A listing of `count` files named `file-0`, `file-1`, …
fn listing_of(count: usize) -> Listing {
    let entries = (0..count)
        .map(|index| {
            DirEntry::new(format!("file-{index}"), EntryKind::File).with_attrs(1024, 1_700_000_000)
        })
        .collect();
    Listing::new(entries)
}

/// The least recently used entry is the one that is evicted.
///
/// The cache is an LRU and not a FIFO: an entry that was **read** is more
/// recently used than an entry that was only written, so a listing the person
/// looked at twice survives a third listing that was never looked at.
#[test]
fn the_least_recently_used_entry_is_evicted() {
    let cache = DirCache::new(2, Duration::from_secs(60), Duration::from_secs(60), false);
    let first = DirKey::new(1, "/a");
    let second = DirKey::new(1, "/b");
    let third = DirKey::new(1, "/c");

    cache.put(&first, listing_of(1), at(0));
    cache.put(&second, listing_of(2), at(1));

    // Reading the first entry makes the **second** one the least recently
    // used.
    let answer = cache.get(&first, at(2));
    assert!(answer.is_hit(), "the first entry is cached");
    assert_eq!(
        answer.listing().map(|l| l.entries.len()),
        Some(1),
        "the first listing is the one that was written"
    );

    cache.put(&third, listing_of(3), at(3));

    assert!(
        !cache.get(&second, at(4)).is_hit(),
        "the least recently used entry is the one that was evicted"
    );
    assert!(
        cache.get(&first, at(4)).is_hit(),
        "the entry that was read is still there"
    );
    assert!(
        cache.get(&third, at(4)).is_hit(),
        "the entry that was written last is there"
    );
    assert_eq!(cache.len(), 2, "the cache holds its capacity and no more");
}

/// An entry expires after its TTL.
///
/// The TTL is measured from the moment the entry was **written**, and the
/// time is an argument — so this test runs in a millisecond and says exactly
/// when the entry goes.
#[test]
fn an_entry_expires_after_its_ttl() {
    let cache = DirCache::new(
        8,
        Duration::from_millis(500),
        Duration::from_millis(500),
        false,
    );
    let key = DirKey::new(1, "/var/log");

    cache.put(&key, listing_of(1), at(0));
    assert!(
        cache.get(&key, at(499)).is_hit(),
        "the entry is still fresh one millisecond before its TTL"
    );
    assert!(
        !cache.get(&key, at(500)).is_hit(),
        "the entry is gone at its TTL: the TTL is the age at which it is stale"
    );
    assert_eq!(
        cache.len(),
        0,
        "an expired entry is dropped, not kept for the eviction to find"
    );
}

/// A TTL of zero lives until the entry is invalidated.
///
/// This is what the schema says for `transfer.dir_cache_ttl_ms` ("0 = until
/// invalidation"), and it is the one case where the entry does **not** grow
/// old.
#[test]
fn ttl_zero_lives_until_invalidated() {
    let cache = DirCache::new(8, Duration::ZERO, Duration::ZERO, false);
    let key = DirKey::new(1, "/var/log");

    cache.put(&key, listing_of(1), at(0));
    assert!(
        cache.get(&key, at(60_000)).is_hit(),
        "an hour later the entry is still there: a TTL of zero never expires"
    );
    assert!(
        cache.get(&key, at(3_600_000)).is_hit(),
        "and it is still there an hour after that"
    );

    cache.invalidate(&key);
    assert!(
        !cache.get(&key, at(3_600_001)).is_hit(),
        "until it is invalidated"
    );
}

/// A negative entry expires on **its own** TTL.
///
/// The negative cache ("this path does not exist") has its own lifetime, and
/// it is shorter than the listing's: a path that does not exist may come back
/// at any moment, so the answer that it does not exist is not kept for long.
#[test]
fn a_negative_entry_expires_on_its_own_ttl() {
    let cache = DirCache::new(
        8,
        Duration::from_secs(60),
        Duration::from_millis(200),
        false,
    );
    let key = DirKey::new(1, "/etc/motd");

    cache.put_missing(&key, at(0));
    assert_eq!(
        cache.get(&key, at(10)),
        CacheAnswer::Missing,
        "the cache knows the path does not exist"
    );
    assert_eq!(
        cache.get(&key, at(199)),
        CacheAnswer::Missing,
        "the negative answer is still there one millisecond before its TTL"
    );
    assert_eq!(
        cache.get(&key, at(200)),
        CacheAnswer::Miss,
        "the negative answer is gone at its own TTL, and not at the listing's"
    );

    // A negative TTL of zero stores nothing at all: the answer "this does not
    // exist" is not a fact that may be kept for ever.
    let no_negatives = DirCache::new(8, Duration::from_secs(60), Duration::ZERO, false);
    no_negatives.put_missing(&key, at(0));
    assert_eq!(
        no_negatives.get(&key, at(0)),
        CacheAnswer::Miss,
        "a negative TTL of zero caches no negative answer at all"
    );
    assert_eq!(no_negatives.len(), 0, "and nothing is stored");
}

/// The strict cache never answers from the cache.
///
/// `transfer.cache_strict` says "always stat the server", which is what a
/// person wants after editing a file with `vi`. In strict mode the cache holds
/// **nothing**: a cache that is never read is a leak.
#[test]
fn strict_never_answers_from_the_cache() {
    let cache = DirCache::new(8, Duration::from_secs(60), Duration::from_secs(60), true);
    let key = DirKey::new(1, "/var/log");

    cache.put(&key, listing_of(3), at(0));
    cache.put_missing(&DirKey::new(1, "/etc/motd"), at(0));

    assert_eq!(
        cache.get(&key, at(1)),
        CacheAnswer::Miss,
        "a strict cache answers nothing, not even a listing it holds"
    );
    assert_eq!(
        cache.get(&DirKey::new(1, "/etc/motd"), at(1)),
        CacheAnswer::Miss,
        "and not even a negative answer"
    );
    assert_eq!(cache.len(), 0, "a strict cache holds nothing at all");
    assert!(cache.is_strict(), "and it says that it is strict");
}

/// A write invalidates the listing of the **parent**.
///
/// A file written in `/var/log` changes the listing of `/var/log` — and it
/// changes the file's own entry, whose size and mtime the panel shows. The
/// parent is the half that is easy to forget, and the file's own entry is the
/// half that is easy to forget twice.
#[test]
fn a_write_invalidates_the_parent_listing() {
    let cache = DirCache::new(8, Duration::from_secs(60), Duration::from_secs(60), false);
    let directory = DirKey::new(1, "/var/log");
    let file = DirKey::new(1, "/var/log/messages");

    cache.put(&directory, listing_of(2), at(0));
    cache.put(&file, listing_of(1), at(0));
    assert!(
        cache.get(&directory, at(1)).is_hit(),
        "the directory is cached"
    );
    assert!(cache.get(&file, at(1)).is_hit(), "the file is cached");

    let erased = cache.invalidate(&file);
    assert_eq!(
        erased, 2,
        "the file's own entry and the parent's are erased"
    );
    assert!(
        !cache.get(&directory, at(2)).is_hit(),
        "the parent's listing is gone: it does not hold the new file"
    );
    assert!(
        !cache.get(&file, at(2)).is_hit(),
        "the file's own entry is gone: its size and mtime are new"
    );

    // The parent of a path is a path, and the root is its own parent.
    assert_eq!(
        emuterra_transfer::dircache::parent_of(b"/var/log").as_deref(),
        Some(&b"/var"[..]),
        "the parent of a directory is the directory above it"
    );
    assert_eq!(
        emuterra_transfer::dircache::parent_of(b"/var").as_deref(),
        Some(&b"/"[..]),
        "the parent of a first-level directory is the root"
    );
    assert_eq!(
        emuterra_transfer::dircache::parent_of(b"/"),
        None,
        "the root has no parent"
    );
    assert_eq!(
        emuterra_transfer::dircache::parent_of(b"log"),
        None,
        "a name without a directory has no parent"
    );
}

/// The session is part of the key.
///
/// Two sessions are two servers, and the listing of `/etc` on one of them is
/// not the listing of `/etc` on the other. A cache that merged them would
/// show one server's directory in the other server's pane.
#[test]
fn a_session_is_part_of_the_key() {
    let cache = DirCache::new(8, Duration::from_secs(60), Duration::from_secs(60), false);
    let first = DirKey::new(1, "/etc");
    let second = DirKey::new(2, "/etc");

    cache.put(&first, listing_of(1), at(0));
    assert!(
        cache.get(&first, at(1)).is_hit(),
        "the first session's listing"
    );
    assert_eq!(
        cache.get(&second, at(1)),
        CacheAnswer::Miss,
        "the other session's listing of the same path is a different fact"
    );

    // A write on one session does not erase the other session's listing.
    let third = DirKey::new(2, "/etc/motd");
    cache.put(&third, listing_of(1), at(0));
    cache.invalidate(&third);
    assert!(
        cache.get(&first, at(2)).is_hit(),
        "a write on the second session does not erase the first one's listing"
    );
}

/// The prefetch batches are of the configured size.
///
/// The last batch is short and there is no empty batch at the end: a batch of
/// nothing is a request that asks the server for no names at all.
#[test]
fn prefetch_batches_are_the_configured_size() {
    let names: Vec<Vec<u8>> = (0..5)
        .map(|index| format!("name-{index}").into_bytes())
        .collect();

    let batches = prefetch_batches(&names, 2);
    assert_eq!(
        batches.len(),
        3,
        "five names in batches of two are three batches"
    );
    assert_eq!(batches[0].len(), 2, "the first batch is full");
    assert_eq!(batches[1].len(), 2, "the second batch is full");
    assert_eq!(batches[2].len(), 1, "the last batch holds the remainder");
    assert_eq!(
        batches[1][1],
        b"name-3".to_vec(),
        "the batches hold the names in order and none is lost"
    );

    assert!(
        prefetch_batches(&names, 0)
            .iter()
            .all(|batch| batch.len() == 1),
        "a batch size of zero is treated as a batch of one, and not as an endless loop"
    );
    assert!(
        prefetch_batches(&names, 64).len() == 1,
        "a batch bigger than the list is one batch"
    );
    assert!(
        prefetch_batches::<Vec<u8>>(&[], 4).is_empty(),
        "no names are no batches"
    );
}

/// A listing is cut at the list limit, and it says so.
///
/// `transfer.file_list_limit` is the row limit of one directory. A listing
/// that was cut carries the number of rows it really had, because a pane that
/// shows 200 000 of 900 000 entries and does not say that is a pane that
/// lies.
#[test]
fn a_listing_is_cut_at_the_list_limit_and_says_so() {
    let cache = DirCache::new(8, Duration::from_secs(60), Duration::from_secs(60), false)
        .with_list_limit(10);
    let key = DirKey::new(1, "/var/log");

    cache.put(&key, listing_of(25), at(0));
    let answer = cache.get(&key, at(1));
    let listing = answer.listing().expect("the listing is cached");
    assert_eq!(listing.entries.len(), 10, "the listing is cut at the limit");
    assert!(listing.truncated, "and it says that it was cut");
    assert_eq!(
        listing.total_entries, 25,
        "and it says how many rows it really had"
    );

    // A listing shorter than the limit is not cut and does not claim to be.
    let cache = DirCache::new(8, Duration::from_secs(60), Duration::from_secs(60), false)
        .with_list_limit(10);
    cache.put(&key, listing_of(3), at(0));
    let listing = cache.get(&key, at(1)).listing().cloned().expect("cached");
    assert_eq!(listing.entries.len(), 3, "a short listing is whole");
    assert!(!listing.truncated, "and it does not claim to be cut");
    assert_eq!(listing.total_entries, 3, "and it holds every row");

    // A limit of zero means no limit.
    let cache = DirCache::new(8, Duration::from_secs(60), Duration::from_secs(60), false)
        .with_list_limit(0);
    cache.put(&key, listing_of(25), at(0));
    let listing = cache.get(&key, at(1)).listing().cloned().expect("cached");
    assert_eq!(listing.entries.len(), 25, "a limit of zero is no limit");
    assert!(!listing.truncated, "and nothing was cut");
}

/// The eight keys are read from the schema.
///
/// The test reads the schema's own defaults through `Settings::default()` and
/// then changes one value, so a reader that answered with a constant instead
/// of with the settings would go red.
#[test]
fn the_settings_are_read_from_the_schema() {
    let settings = Settings::default();
    let read = DirCacheSettings::from_settings(&settings);

    // The schema's own defaults (`crates/emuterra-session/src/defaults/`):
    // 4096 entries, a TTL of 5000 ms, a negative TTL of 1000 ms, strict off,
    // prefetch on, 64 and 256 for the two batch sizes, 200000 rows per
    // directory.
    assert_eq!(read.entries, 4096);
    assert_eq!(read.ttl, Duration::from_millis(5000));
    assert_eq!(read.negative_ttl, Duration::from_millis(1000));
    assert!(!read.strict, "the strict mode is off by default");
    assert!(read.prefetch, "the background fetch is on by default");
    assert_eq!(read.prefetch_batch, 64);
    assert_eq!(read.list_batch_size, 256);
    assert_eq!(read.file_list_limit, 200_000);

    // The same, read from a file that changes one of them.
    let mut changed = Settings::default();
    changed
        .set("transfer.dir_cache_ttl_ms", "250")
        .expect("the key is in the schema");
    let read = DirCacheSettings::from_settings(&changed);
    assert_eq!(
        read.ttl,
        Duration::from_millis(250),
        "the reader follows the settings and not a constant of its own"
    );
    assert_eq!(
        read.negative_ttl,
        Duration::from_millis(1000),
        "the other keys are untouched by the one that changed"
    );

    // The cache the settings describe carries them.
    let cache = read.cache();
    assert_eq!(cache.capacity(), 4096);
    assert!(!cache.is_strict());
}

/// The one parent rule the pane and the sshfs backend share; the root is the answer
/// wherever `parent_of` has none.
#[test]
fn parent_or_root_answers_a_path_for_every_edge_case() {
    use emuterra_transfer::dircache::parent_or_root;
    for (input, want) in [
        (&b"/var/log"[..], &b"/var"[..]),
        (b"/var/log/", b"/var"),
        (b"/var//", b"/"),
        (b"/var", b"/"),
        (b"/", b"/"),
        (b"//", b"/"),
        (b"", b"/"),
        (b".", b"/"),
        (b"srv", b"/"),
        (b"var/log", b"var"),
        (b"/caf\xc3\xa9/x", b"/caf\xc3\xa9"),
    ] {
        assert_eq!(parent_or_root(input), want, "parent of {input:?}");
    }
}
