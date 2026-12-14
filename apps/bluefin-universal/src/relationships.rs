//! Canonical, account-owned series and movie relationships for desktop.
use crate::{
    catalog::{PAGE_SIZE, Page, Request},
    protocol::{self, Item, Result, Session},
};
use bluefin_contract::public_catalog::{
    CatalogId, CatalogMovieCollectionId, CatalogMovieCollectionPage,
    CatalogMovieCollectionReference, CatalogRecord,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Detail {
    pub item: Uuid,
    pub series: Option<Item>,
    pub collections: Vec<Item>,
    pub other: Vec<Item>,
    pub franchise: Option<CatalogMovieCollectionReference>,
    pub films: Vec<Film>,
    pub problem: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Film {
    pub record: CatalogRecord,
    pub owned: Vec<Item>,
}
async fn get(session: &Session, path: &str, query: &[(&str, String)]) -> Result<Value> {
    protocol::request(&session.base, &session.token, "GET", path, query, None).await
}
async fn item(session: &Session, id: Uuid) -> Result<Option<Item>> {
    let value = match get(
        session,
        &format!("Users/{}/Items/{id}", session.user),
        &[(
            "Fields",
            "SeriesName,SeriesId,SeasonId,ParentId,ProviderIds".into(),
        )],
    )
    .await
    {
        Ok(value) => value,
        Err(error) if error == "Server returned HTTP 404" => return Ok(None),
        Err(error) => return Err(error),
    };
    let item: Item = serde_json::from_value(value).map_err(|_| "Invalid relationship item.")?;
    if item.id != id {
        return Err("The library returned a different item.".into());
    }
    Ok(Some(item))
}
pub async fn series(session: &Session, id: Uuid) -> Result<Option<Item>> {
    let Some(current) = item(session, id).await? else {
        return Ok(None);
    };
    if current.kind == "Series" {
        return Ok(Some(current));
    }
    if !matches!(current.kind.as_str(), "Episode" | "Season") {
        return Ok(None);
    }
    let ancestors = get(
        session,
        &format!("Items/{id}/Ancestors"),
        &[("UserId", session.user.to_string())],
    )
    .await?;
    let rows = ancestors
        .as_array()
        .filter(|v| v.len() <= 128)
        .ok_or("Invalid series ancestry.")?;
    let canonical = rows
        .iter()
        .find(|row| row["Type"] == "Series")
        .map(|row| {
            row["Id"]
                .as_str()
                .ok_or("Invalid series ancestor.")
                .and_then(|id| Uuid::parse_str(id).map_err(|_| "Invalid series ancestor."))
        })
        .transpose()?
        .or(current.series_id);
    match canonical {
        Some(id) => Ok(item(session, id).await?.filter(|v| v.kind == "Series")),
        None => Ok(None),
    }
}
pub fn collections_request(session: &Session, id: Uuid) -> Request {
    Request {
        path: format!("Items/{id}/Collections"),
        query: vec![("UserId", session.user.to_string())],
        canonical_season: None,
    }
}
pub fn movies_request(session: &Session, id: Uuid, exclude: Uuid) -> Request {
    let mut request = Request::items(session.user, "Movie", Some(id));
    request.query.extend([
        ("ExcludeItemIds", exclude.to_string()),
        ("CollapseBoxSetItems", "false".into()),
        ("SortBy", "PremiereDate,SortName".into()),
        ("SortOrder", "Ascending".into()),
    ]);
    request
}
fn provider(item: &Item, key: &str) -> Option<String> {
    let value = item
        .provider_ids
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))?
        .1;
    bluefin_contract::library_identity::normalize_provider_id(key, value).map(|(_, v)| v)
}
fn reference(value: &CatalogMovieCollectionReference) -> Result<u64> {
    let CatalogMovieCollectionId::TmdbCollection(id) = value.id;
    if id == 0
        || id >= 1_000_000_000_000_000
        || value.title.trim().is_empty()
        || value.title.chars().count() > 256
        || value.title.chars().any(char::is_control)
    {
        return Err("Invalid film-series relationship.".into());
    }
    Ok(id)
}
async fn load_movie(session: &Session, movie: &Item, out: &mut Detail) -> Result<()> {
    let request = collections_request(session, movie.id);
    let mut start = 0;
    loop {
        let value = crate::catalog::page(session, &request, start).await?;
        if value.items.iter().any(|v| v.kind != "BoxSet") {
            return Err("Invalid movie collections.".into());
        }
        start = value.next;
        let more = value.more();
        out.collections.extend(value.items);
        if !more {
            break;
        }
    }
    let mut seen = std::collections::HashSet::new();
    for collection in &out.collections {
        let page = crate::catalog::page(
            session,
            &movies_request(session, collection.id, movie.id),
            0,
        )
        .await?;
        for item in page.items {
            if item.id != movie.id && item.kind == "Movie" && seen.insert(item.id) {
                out.other.push(item)
            }
        }
    }
    let collection =
        if let Some(id) = provider(movie, "TmdbCollection").and_then(|id| id.parse::<u64>().ok()) {
            Some(CatalogMovieCollectionReference {
                id: CatalogMovieCollectionId::TmdbCollection(id),
                title: "Film series".into(),
            })
        } else if let Some(id) = provider(movie, "Tmdb").and_then(|id| id.parse::<u64>().ok()) {
            let record: CatalogRecord = serde_json::from_value(
                get(session, &format!("Bluefin/Catalog/Details/movie/{id}"), &[]).await?,
            )
            .map_err(|_| "Invalid movie catalog detail.")?;
            if record.id != CatalogId::TmdbMovie(id) {
                return Err("The catalog returned a different movie.".into());
            }
            record.movie_collection
        } else {
            None
        };
    let Some(collection) = collection else {
        return Ok(());
    };
    let id = reference(&collection)?;
    out.franchise = Some(collection);
    let mut start = 0u32;
    loop {
        let page: CatalogMovieCollectionPage = serde_json::from_value(
            get(
                session,
                &format!("Bluefin/Catalog/MovieCollections/{id}"),
                &[
                    ("startIndex", start.to_string()),
                    ("limit", PAGE_SIZE.to_string()),
                ],
            )
            .await?,
        )
        .map_err(|_| "Invalid film-series catalog page.")?;
        let end = start + page.results.len() as u32;
        if reference(&page.collection)? != id
            || page.total_results > 4096
            || page.results.len() > PAGE_SIZE
            || (!page.results.is_empty() && end > page.total_results)
            || (page.results.is_empty() && start < page.total_results)
            || page.next_start_index != (end < page.total_results).then_some(end)
        {
            return Err("The film-series catalog returned an incomplete page.".into());
        }
        out.franchise = Some(page.collection);
        for record in page.results {
            let CatalogId::TmdbMovie(movie_id) = record.id else {
                return Err("Invalid film-series member.".into());
            };
            if movie_id == 0
                || record
                    .movie_collection
                    .as_ref()
                    .is_some_and(|v| v.id != CatalogMovieCollectionId::TmdbCollection(id))
            {
                return Err("A film belongs to a different series.".into());
            }
            let mut request = Request::items(session.user, "Movie", None);
            request.query.extend([
                ("AnyProviderIdEquals", format!("Tmdb.{movie_id}")),
                ("CollapseBoxSetItems", "false".into()),
                ("Fields", "ProviderIds,Overview".into()),
            ]);
            let mut owned = vec![];
            let mut cursor = 0;
            loop {
                let page = crate::catalog::page(session, &request, cursor).await?;
                for item in &page.items {
                    if item.kind != "Movie"
                        || provider(item, "Tmdb").as_deref() != Some(&movie_id.to_string())
                    {
                        return Err("The library did not apply the exact movie identity.".into());
                    }
                }
                cursor = page.next;
                let more = page.more();
                owned.extend(page.items);
                if !more {
                    break;
                }
            }
            for item in &owned {
                if item.id != movie.id && seen.insert(item.id) {
                    out.other.push(item.clone());
                }
            }
            out.films.push(Film { record, owned });
        }
        match page.next_start_index {
            Some(next) => start = next,
            None => break,
        }
    }
    Ok(())
}
pub async fn detail(session: &Session, item: &Item) -> Detail {
    let mut result = Detail {
        item: item.id,
        ..Default::default()
    };
    let loading = match item.kind.as_str() {
        "Episode" | "Season" => match series(session, item.id).await {
            Ok(series) => {
                result.series = series;
                Ok(())
            }
            Err(error) => Err(error),
        },
        "Movie" => load_movie(session, item, &mut result).await,
        _ => Ok(()),
    };
    if let Err(error) = loading {
        result.problem = error;
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relationship_queries_bind_exact_identity_and_keep_chronological_server_order() {
        let session = Session {
            base: url::Url::parse("https://library.example/").unwrap(),
            token: "synthetic".into(),
            user: Uuid::from_u128(1),
        };
        let request = movies_request(&session, Uuid::from_u128(2), Uuid::from_u128(3));
        assert!(
            request
                .query
                .contains(&("ExcludeItemIds", Uuid::from_u128(3).to_string()))
        );
        assert!(
            request
                .query
                .contains(&("SortBy", "PremiereDate,SortName".into()))
        );
        assert!(
            provider(
                &Item {
                    provider_ids: [("TmdbCollection".into(), "007".into())].into(),
                    ..Default::default()
                },
                "TmdbCollection"
            )
            .is_none()
        );
        assert_eq!(
            provider(
                &Item {
                    provider_ids: [("TmdbCollection".into(), "7".into())].into(),
                    ..Default::default()
                },
                "TmdbCollection"
            ),
            Some("7".into())
        );
    }
}
