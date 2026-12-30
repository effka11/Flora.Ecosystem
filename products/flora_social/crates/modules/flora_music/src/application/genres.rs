use std::collections::HashMap;
use std::sync::Arc;

use flora_music_contracts::{
    MusicGenreCatalogDto, MusicGenreCollectionDto, MusicGenreDto, MusicGenrePageDto,
    MusicSubgenreDto,
};
use uuid::Uuid;

use crate::application::tracks::TrackService;
use crate::domain::genre_catalog;
use crate::infrastructure::MusicRepo;
use crate::infrastructure::repo::TrackListRow;

pub struct GenreService {
    repo: Arc<MusicRepo>,
    tracks: Arc<TrackService>,
}

impl GenreService {
    pub fn new(repo: Arc<MusicRepo>, tracks: Arc<TrackService>) -> Self {
        Self { repo, tracks }
    }

    pub async fn catalog(&self) -> Result<MusicGenreCatalogDto, sqlx::Error> {
        let counts = self.repo.platform_scope_counts().await?;
        let mut genres = Vec::with_capacity(genre_catalog::ENTRIES.len());
        for entry in genre_catalog::ENTRIES {
            let mut subgenres = Vec::with_capacity(entry.subgenres.len());
            for sub in entry.subgenres {
                subgenres.push(MusicSubgenreDto {
                    id: sub.id.to_string(),
                    title: sub.title.to_string(),
                    description: None,
                    track_count: subgenre_count(&counts, sub.id),
                });
            }
            genres.push(MusicGenreDto {
                id: entry.id.to_string(),
                title: entry.title.to_string(),
                description: None,
                track_count: genre_count(&counts, entry.id),
                subgenres,
            });
        }
        Ok(MusicGenreCatalogDto { genres })
    }

    pub async fn page(
        &self,
        user: Uuid,
        genre_id: &str,
        subgenre_id: Option<&str>,
    ) -> Result<Option<MusicGenrePageDto>, sqlx::Error> {
        let Some(genre_entry) = genre_catalog::find_genre(genre_id) else {
            return Ok(None);
        };
        if let Some(sub) = subgenre_id
            && genre_catalog::find_subgenre(genre_id, sub).is_none()
        {
            return Ok(None);
        }

        let scope_sub = subgenre_id.filter(|s| !s.is_empty());
        let counts = self.repo.platform_scope_counts().await?;
        let mut subgenres = Vec::with_capacity(genre_entry.subgenres.len());
        for sub in genre_entry.subgenres {
            subgenres.push(MusicSubgenreDto {
                id: sub.id.to_string(),
                title: sub.title.to_string(),
                description: None,
                track_count: subgenre_count(&counts, sub.id),
            });
        }
        let genre = MusicGenreDto {
            id: genre_entry.id.to_string(),
            title: genre_entry.title.to_string(),
            description: None,
            track_count: genre_count(&counts, genre_entry.id),
            subgenres,
        };

        let active_subgenre = if let Some(sub_id) = scope_sub {
            let active = genre_catalog::find_subgenre(genre_id, sub_id).expect("checked");
            Some(MusicSubgenreDto {
                id: active.id.to_string(),
                title: active.title.to_string(),
                description: None,
                track_count: subgenre_count(&counts, sub_id),
            })
        } else {
            None
        };

        let popular = self
            .repo
            .list_popular_platform_by_scope(Some(genre_entry.id), scope_sub, 12)
            .await?;
        let new_tracks = self
            .repo
            .list_new_platform_by_scope(Some(genre_entry.id), scope_sub, 12)
            .await?;

        let collections = vec![
            self.build_collection("popular", "Популярное", popular, user)
                .await?,
            self.build_collection("new", "Новое", new_tracks, user)
                .await?,
        ];

        Ok(Some(MusicGenrePageDto {
            genre,
            active_subgenre,
            collections,
        }))
    }

    async fn build_collection(
        &self,
        id: &str,
        title: &str,
        rows: Vec<TrackListRow>,
        _user: Uuid,
    ) -> Result<MusicGenreCollectionDto, sqlx::Error> {
        let tracks = self.tracks.map_tracks(force_platform_scope(rows)).await?;
        Ok(MusicGenreCollectionDto {
            id: id.to_string(),
            title: title.to_string(),
            tracks,
        })
    }
}

fn force_platform_scope(mut rows: Vec<TrackListRow>) -> Vec<TrackListRow> {
    for r in &mut rows {
        r.scope = 1;
        r.tags = None;
    }
    rows
}

/// `COUNT(*) WHERE genre_id = g OR genre_id LIKE 'g-%'` from grouped counts.
fn genre_count(counts: &HashMap<String, i64>, genre_id: &str) -> i32 {
    let prefix = format!("{genre_id}-");
    let total = counts.get(genre_id).copied().unwrap_or(0)
        + counts
            .iter()
            .filter(|(key, _)| key.starts_with(&prefix))
            .map(|(_, count)| *count)
            .sum::<i64>();
    i32::try_from(total).unwrap_or(i32::MAX)
}

/// `COUNT(*) WHERE genre_id = sub` from grouped counts.
fn subgenre_count(counts: &HashMap<String, i64>, subgenre_id: &str) -> i32 {
    i32::try_from(counts.get(subgenre_id).copied().unwrap_or(0)).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_counts_match_exact_plus_prefix_semantics() {
        let counts = HashMap::from([
            ("rock".to_string(), 2),
            ("rock-punk".to_string(), 3),
            ("rock-metal".to_string(), 4),
            ("rockish".to_string(), 5),
            ("jazz".to_string(), 1),
        ]);
        assert_eq!(genre_count(&counts, "rock"), 9);
        assert_eq!(genre_count(&counts, "jazz"), 1);
        assert_eq!(genre_count(&counts, "blues"), 0);
        assert_eq!(subgenre_count(&counts, "rock-punk"), 3);
        assert_eq!(subgenre_count(&counts, "rock-blues"), 0);
    }
}
