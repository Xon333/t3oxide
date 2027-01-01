const MIN_CLASS: u32 = 4;
const MAX_CLASS: u32 = 16;
const BUCKETS: usize = (MAX_CLASS - MIN_CLASS + 1) as usize;
const MAX_PER_BUCKET: usize = 256;
const MAX_RETAINED_BYTES: usize = 512 * 1024;
const LOWER_SCAN: usize = 4;
const UPPER_CLASSES: usize = 2;

#[derive(Debug, Default)]
pub(crate) struct StringPool {
    buckets: [Vec<String>; BUCKETS],
    retained_bytes: usize,
}

#[inline]
fn class_for_request(cap: usize) -> Option<usize> {
    let class = cap
        .max(1)
        .next_power_of_two()
        .trailing_zeros()
        .max(MIN_CLASS);
    (class <= MAX_CLASS).then(|| (class - MIN_CLASS) as usize)
}

#[inline]
fn class_for_capacity(cap: usize) -> Option<usize> {
    if cap < (1 << MIN_CLASS) {
        return None;
    }
    let class = usize::BITS - 1 - cap.leading_zeros();
    (class <= MAX_CLASS).then(|| (class - MIN_CLASS) as usize)
}

impl StringPool {
    #[inline]
    pub(crate) fn take(&mut self, len: usize) -> String {
        let Some(first) = class_for_request(len) else {
            return String::with_capacity(len);
        };
        if first > 0 {
            let below = &mut self.buckets[first - 1];
            let scan = below.len().saturating_sub(LOWER_SCAN);
            if let Some(pos) = below[scan..].iter().rposition(|s| s.capacity() >= len) {
                let s = below.swap_remove(scan + pos);
                self.retained_bytes -= s.capacity();
                return s;
            }
        }
        let last = (first + UPPER_CLASSES).min(BUCKETS - 1);
        for bucket in &mut self.buckets[first..=last] {
            if let Some(s) = bucket.pop() {
                self.retained_bytes -= s.capacity();
                return s;
            }
        }
        String::with_capacity(1 << (first as u32 + MIN_CLASS))
    }

    #[inline]
    pub(crate) fn put(&mut self, mut s: String) {
        let cap = s.capacity();
        let Some(class) = class_for_capacity(cap) else {
            return;
        };
        let bucket = &mut self.buckets[class];
        if bucket.len() >= MAX_PER_BUCKET || self.retained_bytes + cap > MAX_RETAINED_BYTES {
            return;
        }
        s.clear();
        self.retained_bytes += cap;
        bucket.push(s);
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.buckets.iter().map(Vec::len).sum()
    }

    #[cfg(test)]
    pub(crate) fn retained_bytes(&self) -> usize {
        self.retained_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_never_returns_a_smaller_buffer_than_requested() {
        let mut pool = StringPool::default();
        for cap in [16, 17, 31, 32, 100, 600, 4096, 5000] {
            pool.put(String::with_capacity(cap));
        }
        for len in [0, 1, 15, 16, 17, 33, 100, 513, 600, 4000, 4097] {
            let s = pool.take(len);
            assert!(s.is_empty());
            assert!(
                s.capacity() >= len,
                "take({len}) returned capacity {}",
                s.capacity()
            );
        }
    }

    #[test]
    fn returned_strings_are_cleared_and_reused() {
        let mut pool = StringPool::default();
        let mut s = String::with_capacity(64);
        s.push_str("previous frame");
        let ptr = s.as_ptr();
        pool.put(s);
        let again = pool.take(20);
        assert!(again.is_empty());
        assert_eq!(again.as_ptr(), ptr, "the pooled buffer should be reused");
        assert_eq!(pool.len(), 0);
        assert_eq!(pool.retained_bytes(), 0);
    }

    #[test]
    fn pool_is_bounded() {
        let mut pool = StringPool::default();
        for _ in 0..10_000 {
            pool.put(String::with_capacity(32));
        }
        assert_eq!(pool.len(), MAX_PER_BUCKET);
        for _ in 0..1_000 {
            pool.put(String::with_capacity(8 * 1024));
        }
        assert!(pool.retained_bytes() <= MAX_RETAINED_BYTES);
        pool.put(String::with_capacity(1 << 20));
        assert!(pool.retained_bytes() <= MAX_RETAINED_BYTES);
        let before = pool.len();
        pool.put(String::with_capacity(4));
        assert_eq!(pool.len(), before);
    }
}
