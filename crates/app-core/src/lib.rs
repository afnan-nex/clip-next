pub mod db;
pub mod error;
pub mod models;
pub mod repositories;
pub mod services;

pub use db::Database;
pub use error::{CoreError, CoreResult};
pub use models::{AppStats, ClipItem, ClipKind, Folder, PasteOutcome, SearchQuery};
pub use services::ClipboardService;

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    fn setup_service() -> (ClipboardService, tempfile::TempDir) {
        let dir = tempdir().expect("tempdir");
        let db = Database::open_in_memory().expect("in-memory db");
        let svc = ClipboardService::new(db, dir.path().join("images")).expect("service");
        (svc, dir)
    }

    #[test]
    fn classifies_text_url_and_code() {
        let (svc, _dir) = setup_service();

        let url_clip = svc
            .capture_text("https://tauri.app/start/")
            .expect("capture url")
            .expect("some");
        assert_eq!(url_clip.kind, ClipKind::Url);

        let rust_clip = svc
            .capture_text("pub fn main() {\n    let x = 42;\n}")
            .expect("capture rust")
            .expect("some");
        assert_eq!(rust_clip.kind, ClipKind::Code);
        assert_eq!(rust_clip.language_hint.as_deref(), Some("rust"));

        let json_clip = svc
            .capture_text(r#"{"name": "ClipNext", "version": 1}"#)
            .expect("capture json")
            .expect("some");
        assert_eq!(json_clip.kind, ClipKind::Code);
        assert_eq!(json_clip.language_hint.as_deref(), Some("json"));

        let text_clip = svc
            .capture_text("Remember to buy coffee beans tomorrow morning.")
            .expect("capture text")
            .expect("some");
        assert_eq!(text_clip.kind, ClipKind::Text);
    }

    #[test]
    fn deduplicates_identical_clips_and_preserves_pinned_on_clear() {
        let (svc, _dir) = setup_service();

        let first = svc.capture_text("hello world").unwrap().unwrap();
        let second = svc.capture_text("hello world").unwrap().unwrap();
        assert_eq!(first.id, second.id);

        let pinned = svc.capture_text("important snippet").unwrap().unwrap();
        svc.toggle_pin(&pinned.id).unwrap();

        svc.clear_unpinned().unwrap();
        let remaining = svc.search(&SearchQuery::default()).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, pinned.id);
    }

    #[test]
    fn folders_and_search_filters_work() {
        let (svc, _dir) = setup_service();

        let folder = svc.create_folder("Work", Some("#3b82f6")).unwrap();
        let c1 = svc.capture_text("SELECT * FROM users;").unwrap().unwrap();
        let _c2 = svc.capture_text("https://example.com").unwrap().unwrap();

        svc.move_to_folder(&c1.id, Some(&folder.id)).unwrap();

        let in_folder = svc
            .search(&SearchQuery {
                folder_id: Some(folder.id.clone()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(in_folder.len(), 1);
        assert_eq!(in_folder[0].id, c1.id);

        let sql_search = svc
            .search(&SearchQuery {
                text: Some("users".to_string()),
                kind: Some(ClipKind::Code),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(sql_search.len(), 1);

        svc.delete_folder(&folder.id).unwrap();
        let after_delete = svc.get_clip(&c1.id).unwrap();
        assert_eq!(after_delete.folder_id, None);
    }

    #[test]
    fn shortcuts_enforce_uniqueness_and_lookup() {
        let (svc, _dir) = setup_service();

        let c1 = svc.capture_text("snippet one").unwrap().unwrap();
        let c2 = svc.capture_text("snippet two").unwrap().unwrap();

        svc.assign_shortcut(&c1.id, Some("Ctrl+Alt+1")).unwrap();
        let conflict = svc.assign_shortcut(&c2.id, Some("Ctrl+Alt+1"));
        assert!(matches!(conflict, Err(CoreError::ShortcutConflict(_))));

        let found = svc.find_by_shortcut("Ctrl+Alt+1").unwrap().unwrap();
        assert_eq!(found.id, c1.id);
    }

    #[test]
    fn captures_image_and_rejects_path_traversal() {
        let (svc, _dir) = setup_service();
        let fake_png = b"\x89PNG\r\n\x1a\nfakebytes";
        let clip = svc.capture_image_png(fake_png, 100, 80).unwrap();
        assert_eq!(clip.kind, ClipKind::Image);
        assert_eq!(clip.image_width, Some(100));
        assert_eq!(clip.image_height, Some(80));

        let rel = clip.image_path.unwrap();
        assert!(svc.resolve_image_path(&rel).unwrap().exists());
        assert!(svc.resolve_image_path("../evil.png").is_err());
    }
}
