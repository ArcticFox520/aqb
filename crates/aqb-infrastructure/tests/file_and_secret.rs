#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Barrier};

use aqb_infrastructure::{DataPaths, FileStorage, SecretError, SecretStore, StorageArea};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use tempfile::tempdir;

#[test]
fn file_storage_saves_reads_hashes_and_deletes() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    let storage = FileStorage::new(paths);

    let stored = storage
        .save(
            StorageArea::Documents,
            Some("../课程 资料.pdf"),
            b"hello world",
        )
        .expect("save");
    assert_eq!(stored.original_filename, "课程 资料.pdf");
    assert_eq!(stored.size_bytes, 11);
    assert_eq!(
        stored.sha256,
        "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
    );
    assert!(!stored.relative_path.contains(".."));
    assert!(stored.relative_path.ends_with(".pdf"));

    assert_eq!(
        storage
            .read(StorageArea::Documents, &stored.relative_path)
            .expect("read"),
        b"hello world"
    );
    assert!(storage
        .delete(StorageArea::Documents, &stored.relative_path)
        .expect("delete"));
    assert!(!storage
        .delete(StorageArea::Documents, &stored.relative_path)
        .expect("delete again"));
    assert!(storage
        .read(StorageArea::Documents, &stored.relative_path)
        .is_err());
}

#[test]
fn file_storage_rejects_path_traversal_and_absolute_paths() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    let storage = FileStorage::new(paths);

    for path in ["../escape.txt", "nested/../../escape.txt", "/etc/passwd"] {
        assert!(
            storage.read(StorageArea::Uploads, path).is_err(),
            "path must be rejected: {path}"
        );
        assert!(
            storage.delete(StorageArea::Uploads, path).is_err(),
            "path must be rejected: {path}"
        );
    }
}

#[test]
fn file_storage_resolve_path_returns_inside_paths_and_rejects_escapes() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    let storage = FileStorage::new(paths.clone());

    let stored = storage
        .save(StorageArea::Documents, Some("doc.pdf"), b"document")
        .expect("save");
    let resolved = storage
        .resolve_path(StorageArea::Documents, &stored.relative_path)
        .expect("resolve");
    assert!(resolved.is_absolute());
    assert_eq!(
        resolved,
        paths
            .documents_dir()
            .join(&stored.relative_path)
            .canonicalize()
            .expect("canonical")
    );
    assert_eq!(
        storage
            .read(StorageArea::Documents, &stored.relative_path)
            .expect("read"),
        b"document"
    );

    for path in ["../escape.txt", "nested/../../escape.txt", "/etc/passwd"] {
        assert!(
            storage.resolve_path(StorageArea::Documents, path).is_err(),
            "path must be rejected: {path}"
        );
    }
    assert!(storage
        .resolve_path(StorageArea::Documents, "missing.pdf")
        .is_err());

    #[cfg(unix)]
    {
        let outside = temp.path().join("outside.pdf");
        std::fs::write(&outside, b"outside").expect("write outside");
        let link = paths.documents_dir().join("escape.pdf");
        std::os::unix::fs::symlink(&outside, &link).expect("symlink");
        assert!(storage
            .resolve_path(StorageArea::Documents, "escape.pdf")
            .is_err());
        assert!(outside.exists());
    }
}

#[cfg(unix)]
#[test]
fn file_storage_rejects_symlink_escapes() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    let storage = FileStorage::new(paths.clone());

    let outside = temp.path().join("outside.txt");
    std::fs::write(&outside, b"outside").expect("write outside file");
    storage
        .save(StorageArea::Uploads, Some("seed.txt"), b"seed")
        .expect("save");
    let link = paths.uploads_dir().join("link.txt");
    std::os::unix::fs::symlink(&outside, &link).expect("symlink");

    assert!(storage.read(StorageArea::Uploads, "link.txt").is_err());
    assert!(storage.delete(StorageArea::Uploads, "link.txt").is_err());
    assert!(outside.exists());
}

#[test]
fn secret_store_creates_a_private_key_and_roundtrips() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    let store = SecretStore::open(&paths).expect("secret store");

    assert!(paths.master_key_path().is_file());
    #[cfg(unix)]
    {
        let dir_mode = std::fs::metadata(paths.secrets_dir())
            .expect("secrets dir metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
        let mode = std::fs::metadata(paths.master_key_path())
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    let token = store.encrypt("sk-secret-value").expect("encrypt");
    assert!(token.starts_with("v1:"));
    assert!(!token.contains("sk-secret-value"));
    assert_eq!(store.decrypt(&token).expect("decrypt"), "sk-secret-value");

    let second_token = store.encrypt("sk-secret-value").expect("encrypt again");
    assert_ne!(token, second_token);

    drop(store);
    let reopened = SecretStore::open(&paths).expect("reopen");
    assert_eq!(
        reopened.decrypt(&token).expect("decrypt"),
        "sk-secret-value"
    );
}

#[test]
fn secret_store_rejects_tampering_wrong_key_and_malformed_tokens() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    let store = SecretStore::open(&paths).expect("secret store");
    let token = store.encrypt("secret").expect("encrypt");

    let encoded = token.strip_prefix("v1:").expect("version prefix");
    let mut bytes = STANDARD.decode(encoded).expect("base64");
    let last = bytes.len() - 1;
    bytes[last] ^= 0x01;
    let tampered = format!("v1:{}", STANDARD.encode(bytes));
    assert!(store.decrypt(&tampered).is_err());

    let other_temp = tempdir().expect("other tempdir");
    let other_paths = DataPaths::new(other_temp.path().join("aqb-next"));
    let other = SecretStore::open(&other_paths).expect("other secret store");
    assert!(other.decrypt(&token).is_err());

    assert!(store.decrypt("v1:not-base64").is_err());
    assert!(store.decrypt("plain-token").is_err());
}

#[test]
fn secret_store_concurrent_first_opens_publish_one_complete_key() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    let barrier = Arc::new(Barrier::new(8));
    let handles: Vec<_> = (0..8)
        .map(|index| {
            let paths = paths.clone();
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                let store = SecretStore::open(&paths).expect("concurrent open");
                store.encrypt(&format!("value-{index}")).expect("encrypt")
            })
        })
        .collect();
    let tokens: Vec<String> = handles
        .into_iter()
        .map(|handle| handle.join().expect("thread"))
        .collect();

    let store = SecretStore::open(&paths).expect("reopen");
    for (index, token) in tokens.iter().enumerate() {
        assert_eq!(
            store.decrypt(token).expect("decrypt"),
            format!("value-{index}")
        );
    }
}

#[test]
fn secret_store_refuses_to_overwrite_a_truncated_key() {
    let temp = tempdir().expect("tempdir");
    let paths = DataPaths::new(temp.path().join("aqb-next"));
    paths.ensure().expect("ensure");
    std::fs::write(paths.master_key_path(), "truncated").expect("write truncated key");

    let result = SecretStore::open(&paths);

    assert!(matches!(result, Err(SecretError::InvalidKey)));
    assert_eq!(
        std::fs::read_to_string(paths.master_key_path()).expect("read key"),
        "truncated"
    );
}
