//! Returning freed decode buffers to the OS.
//!
//! glibc's allocator normally keeps a large freed allocation mapped for
//! reuse instead of giving it back with `munmap`, so after a big picture is
//! decoded and then dropped, RSS can stay at the high-water mark indefinitely
//! even though nothing still references that memory. Every decode here is
//! tens of megabytes, so this adds up to most of the difference between what
//! Nazra is actually using and what `top` reports. Calling `malloc_trim`
//! after a decode (successful or not) or a cache eviction asks glibc to hand
//! the now-unused pages back, which is what keeps RSS tracking real usage
//! instead of the peak ever reached.
//!
//! This is a no-op, safe on any platform: only Linux with glibc actually
//! implements `malloc_trim`; elsewhere the call below simply does not exist,
//! so the function is a no-op there instead of failing to build.

#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn release_free_memory() {
    extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }
    // Safe: malloc_trim only touches the allocator's own free lists and pads
    // the very last brk-managed chunk by `pad` bytes; 0 asks it to trim as
    // much as it safely can.
    unsafe {
        malloc_trim(0);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn release_free_memory() {}
