//! Gives freed memory back to the operating system after a pane closes.
//!
//! A flooded pane holds tens of megabytes of scrollback. Dropping the pane frees them to the
//! allocator, and glibc keeps the freed pages in its arenas, so the process' resident size
//! stayed at the flood's peak. `malloc_trim(0)` returns the free pages. It exists on glibc
//! only: on every other platform this is a no-op.

/// Returns the allocator's free pages to the operating system, where the platform can.
pub fn trim() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: `malloc_trim` takes no pointers and only releases memory the allocator
        // already holds free; it is safe to call from any thread at any time.
        unsafe {
            libc::malloc_trim(0);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn trimming_twice_in_a_row_is_harmless() {
        super::trim();
        super::trim();
    }
}
