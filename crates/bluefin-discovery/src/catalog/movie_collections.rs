//! Exact TMDB collection membership, independent of library collection materialization.
//! Source: https://developer.themoviedb.org/reference/collection-details
use super::metadata::{
    MetadataDocument, failure, invalid_document, source, transient, video_record,
};
use super::{CatalogService, cache_entry, timestamp};
use bluefin_catalog::SourceStatus;
use bluefin_contract::public_catalog::{
    CatalogFailure, CatalogKind, CatalogMovieCollectionId, CatalogMovieCollectionPage,
    CatalogMovieCollectionReference,
};
use serde_json::Value;
use std::{collections::HashSet, time::Duration};

const MAX_MEMBERS: usize = 4096;

/// A provider reference is never inferred from a title or a movie ID.
pub(super) fn reference(value: &Value) -> Option<CatalogMovieCollectionReference> {
    let id = value["id"]
        .as_u64()
        .filter(|id| *id > 0 && *id < 1_000_000_000_000_000)?;
    let title = value["name"].as_str()?.trim();
    if title.is_empty() || title.chars().count() > 256 || title.chars().any(char::is_control) {
        return None;
    }
    Some(CatalogMovieCollectionReference {
        id: CatalogMovieCollectionId::TmdbCollection(id),
        title: title.into(),
    })
}

impl CatalogService {
    /// Reads an exact collection using server-owned provider configuration, ordered
    /// across the whole response before slicing. No private library state is queried.
    pub async fn metadata_movie_collection(
        &self,
        id: u64,
        start: u32,
        limit: u32,
    ) -> Result<CatalogMovieCollectionPage, CatalogFailure> {
        if id == 0
            || id >= 1_000_000_000_000_000
            || start > MAX_MEMBERS as u32
            || !(1..=200).contains(&limit)
        {
            return Err(failure(vec![source(
                "tmdb",
                SourceStatus::UnsupportedIdentity,
                timestamp(),
            )]));
        }
        let key = id.to_string();
        let cell = cache_entry(&self.movie_collections, &key, Duration::from_secs(900), 128).await;
        let result = cell
            .get_or_init(|| async {
                let _permit = match tokio::time::timeout(
                    Duration::from_secs(3),
                    self.network.acquire(),
                )
                .await
                {
                    Ok(Ok(permit)) => permit,
                    _ => {
                        return Err(failure(vec![source(
                            "tmdb",
                            SourceStatus::RateLimited,
                            timestamp(),
                        )]));
                    }
                };
                let document: MetadataDocument = if !self.configured_tmdb {
                    if let Some(reader) = &self.metadata_reader {
                        reader.movie_collection(id).await
                    } else {
                        self.direct.movie_collection(id).await.into()
                    }
                } else {
                    self.direct.movie_collection(id).await.into()
                };
                project(id, document)
            })
            .await
            .clone();
        if result
            .as_ref()
            .map_or(true, |page| transient(&page.sources))
        {
            self.movie_collections.lock().await.remove(&key);
        }
        let mut page = result?;
        let end = (start.saturating_add(limit)).min(page.total_results);
        page.results = page
            .results
            .into_iter()
            .skip(start as usize)
            .take(limit as usize)
            .collect();
        page.next_start_index = (end < page.total_results).then_some(end);
        Ok(page)
    }
}

fn project(
    id: u64,
    document: MetadataDocument,
) -> Result<CatalogMovieCollectionPage, CatalogFailure> {
    let mut sources = vec![source("tmdb", document.status, document.observed_at)];
    let value = document.body.ok_or_else(|| failure(sources.clone()))?;
    if value["id"].as_u64() != Some(id) {
        sources[0].status = if value["id"].as_u64().is_some() {
            SourceStatus::IdentityMismatch
        } else {
            SourceStatus::InvalidResponse
        };
        return Err(failure(sources));
    }
    let collection = reference(&value).ok_or_else(|| invalid_document(&sources))?;
    let parts = value["parts"]
        .as_array()
        .filter(|rows| rows.len() <= MAX_MEMBERS)
        .ok_or_else(|| invalid_document(&sources))?;
    let mut seen = HashSet::new();
    let mut records = Vec::with_capacity(parts.len());
    for part in parts {
        if part
            .get("media_type")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind != "movie")
        {
            return Err(invalid_document(&sources));
        }
        let record =
            video_record(CatalogKind::Movie, part).ok_or_else(|| invalid_document(&sources))?;
        if seen.insert(record.id) {
            // Unreleased/unknown dates follow released titles, with provider ID as a stable tie-break.
            let date = part["release_date"]
                .as_str()
                .filter(|date| valid_date(date))
                .unwrap_or("9999-99-99")
                .to_owned();
            records.push((date, part["id"].as_u64().unwrap_or(0), record));
        }
    }
    records.sort_by(|left, right| (&left.0, left.1).cmp(&(&right.0, right.1)));
    let results: Vec<_> = records
        .into_iter()
        .map(|(_, _, mut record)| {
            record.movie_collection = Some(collection.clone());
            record
        })
        .collect();
    Ok(CatalogMovieCollectionPage {
        collection,
        total_results: results.len() as u32,
        results,
        next_start_index: None,
        sources,
    })
}

fn valid_date(date: &str) -> bool {
    let bytes = date.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bluefin_contract::public_catalog::CatalogId;
    use serde_json::json;

    fn document(value: Value) -> MetadataDocument {
        MetadataDocument {
            body: Some(value),
            observed_at: 123,
            status: SourceStatus::Complete,
        }
    }

    #[test]
    fn movie_collection_projects_exact_members_and_orders_before_paging() {
        let page = project(7, document(json!({
            "id":7,"name":"Exact collection","apiKey":"secret",
            "parts":[
                {"id":30,"title":"Later","release_date":"2003-01-01","mediaInfo":{"userId":"secret"}},
                {"id":10,"title":"Earlier","release_date":"1999-01-01"},
                {"id":40,"title":"Unreleased","release_date":""},
                {"id":20,"title":"Second","release_date":"2001-01-01"},
                {"id":10,"title":"Earlier","release_date":"1999-01-01"}
            ]
        }))).unwrap();
        assert_eq!(page.total_results, 4);
        assert_eq!(
            page.results.iter().map(|row| row.id).collect::<Vec<_>>(),
            [
                CatalogId::TmdbMovie(10),
                CatalogId::TmdbMovie(20),
                CatalogId::TmdbMovie(30),
                CatalogId::TmdbMovie(40)
            ]
        );
        assert!(
            page.results
                .iter()
                .all(|row| row.movie_collection.as_ref() == Some(&page.collection))
        );
        assert!(!serde_json::to_string(&page).unwrap().contains("secret"));
    }

    #[test]
    fn movie_collection_rejects_wrong_identity_and_mixed_media_types() {
        let wrong =
            project(7, document(json!({"id":8,"name":"Same name","parts":[]}))).unwrap_err();
        assert_eq!(wrong.status(), SourceStatus::IdentityMismatch);
        let mixed = project(
            7,
            document(json!({"id":7,"name":"Collection",
            "parts":[{"id":1,"title":"Not a film","media_type":"tv"}]})),
        )
        .unwrap_err();
        assert_eq!(mixed.status(), SourceStatus::InvalidResponse);
        assert!(reference(&json!({"id":0,"name":"Invalid"})).is_none());
        assert!(reference(&json!({"id":7,"name":""})).is_none());
    }
}
