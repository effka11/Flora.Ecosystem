//! Bounded TTL-cache insertion helpers.
//!
//! Recommendation caches keyed by user/scope are process-lifetime maps. A
//! plain `insert` never drops expired entries and grows with every distinct
//! key, so these helpers prune expired rows and evict the soonest-expiring
//! entry once the map reaches its cap.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::Instant;

/// Inserts `value` under `key`, keeping `map` bounded.
///
/// Expired entries are dropped first; if the map is still at `max_entries`
/// and the key is new, the entry that expires soonest is evicted. Updating an
/// existing key never evicts another entry.
pub fn bounded_insert<K, V>(
    map: &mut HashMap<K, V>,
    key: K,
    value: V,
    now: Instant,
    max_entries: usize,
    expires_at: impl Fn(&V) -> Instant,
) where
    K: Eq + Hash + Clone,
{
    map.retain(|_, entry| expires_at(entry) > now);
    let cap = max_entries.max(1);
    if map.len() >= cap
        && !map.contains_key(&key)
        && let Some(oldest) = map
            .iter()
            .min_by_key(|(_, entry)| expires_at(entry))
            .map(|(key, _)| key.clone())
    {
        map.remove(&oldest);
    }
    map.insert(key, value);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct Entry {
        id: u8,
        expires_at: Instant,
    }

    fn entry(id: u8, expires_at: Instant) -> Entry {
        Entry { id, expires_at }
    }

    #[test]
    fn expired_entries_are_dropped_on_insert() {
        let now = Instant::now();
        let mut map = HashMap::new();
        map.insert(1u8, entry(1, now - Duration::from_secs(1)));
        map.insert(2u8, entry(2, now + Duration::from_secs(60)));

        bounded_insert(
            &mut map,
            3,
            entry(3, now + Duration::from_secs(60)),
            now,
            8,
            |entry| entry.expires_at,
        );

        assert!(!map.contains_key(&1));
        assert!(map.contains_key(&2));
        assert!(map.contains_key(&3));
    }

    #[test]
    fn full_cache_evicts_the_soonest_expiring_entry() {
        let now = Instant::now();
        let mut map = HashMap::new();
        map.insert(1u8, entry(1, now + Duration::from_secs(10)));
        map.insert(2u8, entry(2, now + Duration::from_secs(60)));
        map.insert(3u8, entry(3, now + Duration::from_secs(30)));

        bounded_insert(
            &mut map,
            4,
            entry(4, now + Duration::from_secs(90)),
            now,
            3,
            |entry| entry.expires_at,
        );

        assert_eq!(map.len(), 3);
        assert!(!map.contains_key(&1));
        assert!(map.contains_key(&2));
        assert!(map.contains_key(&3));
        assert!(map.contains_key(&4));
    }

    #[test]
    fn updating_an_existing_key_does_not_evict_another_entry() {
        let now = Instant::now();
        let mut map = HashMap::new();
        map.insert(1u8, entry(1, now + Duration::from_secs(10)));
        map.insert(2u8, entry(2, now + Duration::from_secs(60)));

        bounded_insert(
            &mut map,
            1,
            entry(9, now + Duration::from_secs(90)),
            now,
            2,
            |entry| entry.expires_at,
        );

        assert_eq!(map.len(), 2);
        assert_eq!(map.get(&1).map(|entry| entry.id), Some(9));
        assert!(map.contains_key(&2));
    }
}
