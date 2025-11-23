// src/app/indexing.rs
// Méthodes d'indexation classique (Tantivy)

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use crossbeam_channel::unbounded;

use crate::search::{FileScanner, SearchIndex, FileWatcher};
use crate::database::Database;
use crate::config::AppConfig;

use super::types::*;
use super::state::XFinderApp;

impl XFinderApp {
    /// Charge l'index Tantivy depuis le disque
    pub fn load_index(&mut self) {
        match SearchIndex::new(&self.index_dir, self.min_ngram_size, self.max_ngram_size) {
            Ok(index) => {
                self.search_index = Some(index);
                self.index_status.is_ready = true;
            }
            Err(e) => {
                self.error_message = Some(format!("Erreur chargement index: {}", e));
                self.index_status.is_ready = false;
            }
        }
    }

    /// Lance une nouvelle indexation dans un thread séparé
    pub fn start_indexing(&mut self, clear_existing: bool) {
        if self.indexing_in_progress {
            return;
        }

        self.indexing_in_progress = true;
        self.error_message = None;
        self.index_status.current_indexed = 0;
        self.index_status.total_to_index = 0;

        if clear_existing {
            self.search_index = None;
            self.file_watcher = None;
            self.index_status.is_ready = false;
        }

        if self.search_index.is_none() && !clear_existing {
            self.load_index();
        }

        for path_str in &self.scan_paths {
            let path = PathBuf::from(path_str);
            if !path.exists() {
                self.error_message = Some(format!("Dossier inexistant: {}", path_str));
                self.indexing_in_progress = false;
                return;
            }
        }

        let index_dir = self.index_dir.clone();
        let scan_paths = self.scan_paths.clone();
        let max_files = if self.no_file_limit { usize::MAX } else { self.max_files_to_index };
        let min_ngram_size = self.min_ngram_size;
        let max_ngram_size = self.max_ngram_size;
        let excluded_extensions = self.excluded_extensions.clone();
        let excluded_patterns = self.excluded_patterns.clone();
        let excluded_dirs = self.excluded_dirs.clone();
        let database = self.database.clone();
        let indexing_paused = self.indexing_paused.clone();

        let (progress_tx, progress_rx) = unbounded::<IndexProgress>();
        self.progress_rx = Some(progress_rx);
        self.indexing_paused.store(false, Ordering::Relaxed);

        std::thread::spawn(move || {
            if clear_existing {
                let _ = SearchIndex::delete_completely(&index_dir);
            }

            let index = match SearchIndex::new(&index_dir, min_ngram_size, max_ngram_size) {
                Ok(idx) => idx,
                Err(_) => return,
            };

            let scanner = FileScanner::new();
            let files_per_path = max_files / scan_paths.len().max(1);

            let mut writer = match index.create_writer() {
                Ok(w) => w,
                Err(_) => return,
            };

            let mut total_indexed = 0;
            let mut db_batch: Vec<crate::database::queries::FileRecord> = Vec::with_capacity(1000);

            for path_str in &scan_paths {
                let scan_path = PathBuf::from(path_str);

                if let Ok(files) = scanner.scan_directory(&scan_path, files_per_path, &excluded_extensions, &excluded_patterns, &excluded_dirs) {
                    let total_files = files.len();

                    for (i, file) in files.iter().enumerate() {
                        while indexing_paused.load(Ordering::Relaxed) {
                            std::thread::sleep(std::time::Duration::from_millis(100));
                        }

                        if i % 1000 == 0 && i > 0 {
                            std::thread::yield_now();
                        }

                        if index.add_file(&mut writer, &file.path, &file.filename).is_ok() {
                            total_indexed += 1;

                            if let Some(ref db) = database {
                                if let Ok(metadata) = std::fs::metadata(&file.path) {
                                    let now = chrono::Utc::now().timestamp();
                                    let file_record = crate::database::queries::FileRecord {
                                        id: format!("{:x}", file.path.as_bytes().iter().fold(0u64, |acc, &b| acc.wrapping_mul(31).wrapping_add(b as u64))),
                                        path: file.path.clone(),
                                        filename: file.filename.clone(),
                                        extension: std::path::Path::new(&file.path).extension().and_then(|s| s.to_str()).map(|s| format!(".{}", s)),
                                        size: metadata.len(),
                                        modified: metadata.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(now),
                                        created: metadata.created().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(now),
                                        hash: crate::hash::hash_file_fast(std::path::Path::new(&file.path)).ok(),
                                        indexed_at: now,
                                    };
                                    db_batch.push(file_record);

                                    if db_batch.len() >= 5000 {
                                        let _ = db.batch_upsert_files(&db_batch);
                                        db_batch.clear();
                                    }
                                }
                            }

                            let _ = progress_tx.send(IndexProgress {
                                indexed_count: total_indexed,
                                total_files,
                                current_path: file.filename.clone(),
                            });
                        }
                    }
                }
            }

            if !db_batch.is_empty() {
                if let Some(ref db) = database {
                    let _ = db.batch_upsert_files(&db_batch);
                }
            }

            let _ = writer.commit();
            let _ = progress_tx.send(IndexProgress {
                indexed_count: total_indexed,
                total_files: total_indexed,
                current_path: "Termine".to_string(),
            });
        });
    }

    pub fn refresh_index(&mut self) {
        self.start_indexing(false);
    }

    pub fn pause_indexing(&mut self) {
        if self.indexing_in_progress {
            self.indexing_paused.store(true, Ordering::Relaxed);
        }
    }

    pub fn resume_indexing(&mut self) {
        if self.indexing_in_progress {
            self.indexing_paused.store(false, Ordering::Relaxed);
        }
    }

    pub fn is_indexing_paused(&self) -> bool {
        self.indexing_paused.load(Ordering::Relaxed)
    }

    pub fn is_path_changed(&self) -> bool {
        if let Some(ref indexed_path) = self.index_status.indexed_path {
            indexed_path != &self.scan_paths.join(", ")
        } else {
            false
        }
    }

    pub fn add_scan_path(&mut self, path: String) {
        if !self.scan_paths.contains(&path) {
            self.scan_paths.push(path);
            self.save_config();
        }
    }

    pub fn remove_scan_path(&mut self, index: usize) {
        if index < self.scan_paths.len() {
            self.scan_paths.remove(index);
            self.save_config();
        }
    }

    pub fn enable_scan_entire_pc(&mut self) {
        self.scan_entire_pc = true;
        self.scan_paths.clear();

        for letter in b'A'..=b'Z' {
            let drive = format!("{}:\\", letter as char);
            let path = PathBuf::from(&drive);
            if path.exists() {
                self.scan_paths.push(drive);
            }
        }

        self.save_config();
        self.error_message = Some(format!("Scan PC complet: {} lecteurs detectes", self.scan_paths.len()));
    }

    pub fn disable_scan_entire_pc(&mut self) {
        self.scan_entire_pc = false;
        self.scan_paths.clear();

        if let Some(downloads) = dirs::download_dir() {
            self.scan_paths.push(downloads.to_string_lossy().to_string());
        }
        self.save_config();
    }

    /// Traite la progression de l'indexation
    pub(crate) fn process_indexing_progress(&mut self) {
        let mut is_done = false;
        let mut final_count = 0;

        if let Some(ref rx) = self.progress_rx {
            while let Ok(progress) = rx.try_recv() {
                self.index_status.current_indexed = progress.indexed_count;
                self.index_status.total_to_index = progress.total_files;

                if progress.current_path == "Termine" {
                    is_done = true;
                    final_count = progress.indexed_count;
                }
            }
        }

        if is_done {
            self.indexing_in_progress = false;
            self.index_status.file_count = final_count;
            self.index_status.last_update = Some(chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string());
            self.index_status.indexed_path = Some(self.scan_paths.join(", "));
            self.error_message = Some(format!("{} fichiers indexes depuis {} dossiers", final_count, self.scan_paths.len()));
            self.progress_rx = None;
            self.load_index();
        }
    }

    /// Active le watchdog sur tous les dossiers surveillés
    pub fn enable_watchdog(&mut self) {
        if self.watchdog_enabled {
            return;
        }

        match FileWatcher::new() {
            Ok(mut watcher) => {
                for path in &self.scan_paths {
                    let _ = watcher.watch(PathBuf::from(path));
                }
                self.file_watcher = Some(watcher);
                self.watchdog_enabled = true;
                self.save_config();
            }
            Err(e) => {
                self.error_message = Some(format!("Erreur watchdog: {}", e));
            }
        }
    }

    /// Désactive le watchdog
    pub fn disable_watchdog(&mut self) {
        self.file_watcher = None;
        self.watchdog_enabled = false;
        self.watchdog_update_count = 0;
        self.save_config();
    }

    /// Traite les événements watchdog
    pub(crate) fn process_watchdog_events(&mut self) {
        if !self.watchdog_enabled {
            return;
        }

        if let Some(ref watcher) = self.file_watcher {
            if let Some(ref index) = self.search_index {
                match watcher.apply_events_batch(index, self.database.as_ref(), &self.excluded_extensions, &self.excluded_patterns, &self.excluded_dirs) {
                    Ok(count) if count > 0 => {
                        self.watchdog_update_count += count;
                        self.index_status.file_count += count;
                    }
                    Err(e) => {
                        self.error_message = Some(format!("Erreur watchdog: {}", e));
                    }
                    _ => {}
                }
            }
        }
    }
}
