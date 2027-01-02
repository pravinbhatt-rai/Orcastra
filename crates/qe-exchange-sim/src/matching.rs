//! Private bridge to the existing C++ matching core.
use std::ffi::{c_int, c_void};

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Fill {
    pub maker: u64,
    pub taker: u64,
    pub price: i64,
    pub quantity: u64,
}

extern "C" {
    fn qes_new() -> *mut c_void;
    fn qes_free(engine: *mut c_void);
    fn qes_submit(
        engine: *mut c_void,
        id: u64,
        owner: u64,
        side: c_int,
        kind: c_int,
        price: i64,
        quantity: u64,
        time: u64,
    ) -> *mut c_void;
    fn qes_rejected(result: *const c_void) -> c_int;
    fn qes_canceled(result: *const c_void) -> c_int;
    fn qes_fill_count(result: *const c_void) -> u64;
    fn qes_fill(result: *const c_void, index: u64) -> Fill;
    fn qes_result_free(result: *mut c_void);
    fn qes_cancel(engine: *mut c_void, id: u64) -> c_int;
}

pub(crate) struct Execution {
    pub fills: Vec<Fill>,
    pub canceled: bool,
}
pub(crate) struct Engine(*mut c_void);

// The engine has no internal concurrency; Simulator access is serialized by
// the caller before it is moved between worker threads.
unsafe impl Send for Engine {}

impl Engine {
    pub fn new() -> Option<Self> {
        // The C++ bridge owns the allocation until Engine is dropped.
        let ptr = unsafe { qes_new() };
        (!ptr.is_null()).then_some(Self(ptr))
    }

    pub fn submit(
        &mut self,
        id: u64,
        owner: u64,
        buy: bool,
        price: Option<i64>,
        quantity: u64,
        time: u64,
    ) -> Option<Result<Execution, ()>> {
        // All pointers are owned by this wrapper and used synchronously.
        unsafe {
            let result = qes_submit(
                self.0,
                id,
                owner,
                if buy { 0 } else { 1 },
                if price.is_some() { 1 } else { 0 },
                price.unwrap_or(0),
                quantity,
                time,
            );
            if result.is_null() {
                return None;
            }
            let outcome = if qes_rejected(result) != 0 {
                Err(())
            } else {
                Ok(Execution {
                    fills: (0..qes_fill_count(result))
                        .map(|i| qes_fill(result, i))
                        .collect(),
                    canceled: qes_canceled(result) != 0,
                })
            };
            qes_result_free(result);
            Some(outcome)
        }
    }

    pub fn cancel(&mut self, id: u64) -> Option<bool> {
        let result = unsafe { qes_cancel(self.0, id) };
        match result {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { qes_free(self.0) };
    }
}
