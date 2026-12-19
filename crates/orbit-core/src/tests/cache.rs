use std::path::{Component, PathBuf};
use std::time::Duration;

use super::*;

struct TempRoot(PathBuf);

impl TempRoot {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("orbit-cache-test-{}", uuid::Uuid::new_v4())))
    }

    fn cache(&self) -> HybridCache {
        HybridCache::new(CacheConfig::new(self.0.clone()))
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn key(cluster: &str) -> CacheKey {
    CacheKey::new(cluster, "ns", "pods")
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Sample {
    name: String,
    count: u32,
}

fn sample() -> Sample {
    Sample {
        name: "web".into(),
        count: 3,
    }
}

fn tmp_files(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.to_string_lossy().contains(".tmp-") {
                found.push(path);
            }
        }
    }
    found
}

#[test]
fn miss_returns_none() {
    let root = TempRoot::new();
    assert_eq!(root.cache().get::<String>(&key("a")), None);
}

#[test]
fn path_for_sanitizes_traversal() {
    let root = TempRoot::new();
    let cache = root.cache();
    let path = cache.path_for(&CacheKey::new("../evil", "a/b", "c:d"));
    assert!(path.starts_with(&root.0));
    assert!(!path.components().any(|c| c == Component::ParentDir));
}

#[test]
fn path_segments_are_case_and_reserved_name_safe() {
    assert_ne!(
        sanitize("Prod").to_lowercase(),
        sanitize("prod").to_lowercase()
    );
    for reserved in ["con", "nul", "aux", "com1", "a.", ".."] {
        let seg = sanitize(reserved);
        let stem = seg.split('.').next().unwrap_or_default();
        assert_ne!(stem.to_lowercase(), reserved.trim_end_matches('.'));
        assert!(!seg.ends_with('.'));
    }
}

#[test]
fn last_write_wins_on_disk_in_runtime() {
    let root = TempRoot::new();
    let cache = root.cache();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(8)
        .enable_all()
        .build()
        .unwrap();
    {
        let _enter = rt.enter();
        for i in 0..200u32 {
            cache.set(&key("a"), &i).unwrap();
        }
    }
    cache.flush();
    assert_eq!(root.cache().get::<u32>(&key("a")), Some(199));
}

#[test]
fn set_then_get_hits_memory() {
    let root = TempRoot::new();
    let cache = root.cache();
    cache.set(&key("a"), &sample()).unwrap();
    assert_eq!(cache.get::<Sample>(&key("a")), Some(sample()));
}

#[test]
fn expired_entry_returns_none() {
    let root = TempRoot::new();
    let cache = root.cache();
    cache
        .set_with_ttl(&key("a"), &sample(), Duration::from_millis(1))
        .unwrap();
    std::thread::sleep(Duration::from_millis(10));
    assert_eq!(cache.get::<Sample>(&key("a")), None);
}

#[test]
fn default_ttl_applies() {
    let root = TempRoot::new();
    let mut config = CacheConfig::new(root.0.clone());
    config.default_ttl = Duration::from_millis(1);
    let cache = HybridCache::new(config);
    cache.set(&key("a"), &sample()).unwrap();
    std::thread::sleep(Duration::from_millis(10));
    assert_eq!(cache.get::<Sample>(&key("a")), None);
}

#[test]
fn set_persists_atomically_without_runtime() {
    let root = TempRoot::new();
    let cache = root.cache();
    cache.set(&key("a"), &sample()).unwrap();
    cache.flush();
    let bytes = fs::read(cache.path_for(&key("a"))).unwrap();
    let envelope: DiskEnvelope = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(envelope.format_version, CACHE_FORMAT_VERSION);
    assert_eq!(envelope.schema_version, 1);
    assert!(tmp_files(&root.0).is_empty());
}

#[test]
fn set_persists_atomically_in_runtime() {
    let root = TempRoot::new();
    let cache = root.cache();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    {
        let _enter = rt.enter();
        cache.set(&key("a"), &sample()).unwrap();
    }
    cache.flush();
    assert!(cache.path_for(&key("a")).exists());
    assert!(tmp_files(&root.0).is_empty());
}

#[test]
fn fresh_instance_reloads_from_disk() {
    let root = TempRoot::new();
    let a = root.cache();
    a.set(&key("a"), &sample()).unwrap();
    a.flush();
    drop(a);

    let b = root.cache();
    assert_eq!(b.get::<Sample>(&key("a")), Some(sample()));
    fs::remove_file(b.path_for(&key("a"))).unwrap();
    assert_eq!(b.get::<Sample>(&key("a")), Some(sample()));
}

#[test]
fn corrupt_file_is_discarded() {
    let root = TempRoot::new();
    let cache = root.cache();
    let path = cache.path_for(&key("a"));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{not json").unwrap();
    assert_eq!(cache.get::<Sample>(&key("a")), None);
    assert!(!path.exists());
}

#[test]
fn schema_version_mismatch_discards() {
    let root = TempRoot::new();
    let old = root.cache();
    old.set(&key("a"), &sample()).unwrap();

    let mut config = CacheConfig::new(root.0.clone());
    config.schema_version = 2;
    let new = HybridCache::new(config);
    assert_eq!(new.get::<Sample>(&key("a")), None);
    assert!(!new.path_for(&key("a")).exists());
}

#[test]
fn expired_disk_entry_discarded() {
    let root = TempRoot::new();
    let old = root.cache();
    old.set_with_ttl(&key("a"), &sample(), Duration::from_millis(1))
        .unwrap();
    std::thread::sleep(Duration::from_millis(10));

    let fresh = root.cache();
    assert_eq!(fresh.get::<Sample>(&key("a")), None);
    assert!(!fresh.path_for(&key("a")).exists());
}

#[test]
fn invalidate_removes_memory_and_disk() {
    let root = TempRoot::new();
    let cache = root.cache();
    cache.set(&key("a"), &sample()).unwrap();
    cache.invalidate(&key("a")).unwrap();
    assert_eq!(cache.get::<Sample>(&key("a")), None);
    assert!(!cache.path_for(&key("a")).exists());
}

#[test]
fn clear_cluster_isolated() {
    let root = TempRoot::new();
    let cache = root.cache();
    cache.set(&key("a"), &sample()).unwrap();
    cache.set(&key("b"), &sample()).unwrap();
    cache.clear_cluster("a").unwrap();

    assert_eq!(cache.get::<Sample>(&key("a")), None);
    assert!(!cache.path_for(&key("a")).exists());
    assert_eq!(cache.get::<Sample>(&key("b")), Some(sample()));
    assert!(cache.path_for(&key("b")).exists());
}

#[test]
fn clear_removes_everything() {
    let root = TempRoot::new();
    let cache = root.cache();
    cache.set(&key("a"), &sample()).unwrap();
    cache.set(&key("b"), &sample()).unwrap();
    cache.clear().unwrap();
    assert_eq!(cache.get::<Sample>(&key("a")), None);
    assert_eq!(cache.get::<Sample>(&key("b")), None);
    assert!(!root.0.exists());
}

#[test]
fn load_from_disk_does_not_overwrite_concurrent_set_or_invalidate() {
    let root = TempRoot::new();
    let k = key("race");

    for _ in 0..25 {
        let seed = root.cache();
        seed.set(&k, &"v1".to_string()).unwrap();

        let cache = root.cache();
        let reader_cache = cache.clone();
        let reader_key = k.clone();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let reader_barrier = barrier.clone();

        let reader = std::thread::spawn(move || {
            reader_barrier.wait();
            for _ in 0..20 {
                let _ = reader_cache.get::<String>(&reader_key);
            }
        });

        barrier.wait();
        cache.set(&k, &"v2".to_string()).unwrap();
        reader.join().unwrap();

        assert_eq!(cache.get::<String>(&k), Some("v2".to_string()));
        assert_eq!(root.cache().get::<String>(&k), Some("v2".to_string()));

        let inv_cache = root.cache();
        let r2 = inv_cache.clone();
        let rk2 = k.clone();
        let b2 = std::sync::Arc::new(std::sync::Barrier::new(2));
        let rb2 = b2.clone();
        let reader2 = std::thread::spawn(move || {
            rb2.wait();
            for _ in 0..20 {
                let _ = r2.get::<String>(&rk2);
            }
        });
        b2.wait();
        inv_cache.invalidate(&k).unwrap();
        reader2.join().unwrap();

        assert_eq!(inv_cache.get::<String>(&k), None);
        assert_eq!(root.cache().get::<String>(&k), None);
    }
}
