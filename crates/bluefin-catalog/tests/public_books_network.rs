//! Optional end-to-end public shelf test. Reads metadata, never media files.
#![cfg(feature = "http")]
use bluefin_catalog::free_libraries_http::FreeLibraryClient;
use serde_json::json;

#[tokio::test]
#[ignore = "uses the live Internet Archive catalog"]
async fn typed_shelves_offer_real_files_without_an_account() {
    let client = FreeLibraryClient::new().unwrap();
    for (shelf, kind, file_kind) in [
        ("books", "book", "book"),
        ("audiobooks", "audiobook", "audio"),
    ] {
        let mut request = json!({"operation":"freeLibraryBrowse", "sourceId":"internet-archive",
            "enabled":true, "freeLibrariesEnabled":true, "country":"unselected", "archiveShelf":shelf});
        let page = client.dispatch(&request).await.unwrap();
        let items = page["items"].as_array().unwrap();
        println!("{shelf}: {} titles", items.len());
        assert!(items.len() >= 5);
        assert!(
            items
                .iter()
                .all(|r| r["kind"] == kind && r["hasChildren"] == true)
        );
        request.as_object_mut().unwrap().remove("archiveShelf");
        request["parentItemId"] = items[0]["id"].clone();
        let detail = client.dispatch(&request).await.unwrap();
        let files = detail["items"].as_array().unwrap();
        println!("{}: {} files", items[0]["title"], files.len());
        assert!(files.iter().any(|r| r["kind"] == file_kind));
    }
}
