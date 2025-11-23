// src/app/state.rs
// Structure principale de l'application et son état

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use crossbeam_channel::Receiver;
use chrono::NaiveDate;

use crate::search::{SearchIndex, SearchResult, FileWatcher};
use crate::audio_player::AudioPlayer;
use crate::database::Database;
use crate::config::AppConfig;
use crate::system::{SystemTray, Scheduler};
use crate::vector::VectorSearchEngine;
use crate::llm::{GroqClient, GroqConfig};
use std::sync::Mutex;

use super::types::*;

/// Structure principale de l'application XFinder
pub struct XFinderApp {
    // Recherche classique
    pub search_query: String,
    pub search_results: Vec<SearchResult>,      // Résultats filtrés/triés (affichés)
    pub raw_search_results: Vec<SearchResult>,  // Résultats bruts de Tantivy (originaux)
    pub search_index: Option<SearchIndex>,
    pub database: Option<Arc<Database>>,         // Base SQLite pour métadonnées
    pub file_watcher: Option<FileWatcher>,
    pub audio_player: Option<AudioPlayer>,
    pub config: AppConfig,                       // Configuration persistante
    pub index_dir: PathBuf,
    pub scan_paths: Vec<String>,
    pub index_status: IndexStatus,
    pub indexing_in_progress: bool,
    pub indexing_paused: Arc<AtomicBool>,
    pub error_message: Option<String>,           // Erreurs mode Classic
    pub assist_me_error: Option<String>,         // Erreurs mode Assist Me
    pub preview_file_path: Option<String>,
    pub max_files_to_index: usize,
    pub no_file_limit: bool,
    pub results_display_limit: usize,
    pub watchdog_enabled: bool,
    pub watchdog_update_count: usize,
    pub scan_entire_pc: bool,
    
    // Options de recherche avancée
    pub search_exact_match: bool,
    pub search_case_sensitive: bool,
    pub search_in_filename: bool,
    pub search_in_path: bool,
    pub search_fuzzy: bool,
    pub fuzzy_distance: u8,
    
    // Configuration de l'indexation (n-grams)
    pub min_ngram_size: usize,
    pub max_ngram_size: usize,
    
    // Filtres et tri
    pub filter_file_type: FileTypeFilter,
    pub filter_date_after: Option<NaiveDate>,
    pub filter_size_min: Option<u64>,  // en bytes
    pub filter_size_max: Option<u64>,  // en bytes
    pub sort_by: SortBy,
    
    // Exclusions d'indexation
    pub excluded_dirs: Vec<String>,      // Dossiers à exclure
    pub excluded_extensions: Vec<String>, // Extensions à exclure (.tmp, .log, etc.)
    pub excluded_patterns: Vec<String>,   // Patterns glob (node_modules, .git, etc.)
    
    // UI state
    pub show_settings_modal: bool,         // Afficher la fenêtre de paramètres
    pub show_statistics_modal: bool,       // Afficher la fenêtre de statistiques
    pub settings_tab: SettingsTab,         // Onglet actif dans les paramètres
    pub new_extension_input: String,       // Input temporaire pour ajouter une extension
    pub new_pattern_input: String,         // Input temporaire pour ajouter un pattern
    pub editing_date_filter: bool,         // Mode édition pour le filtre de date
    pub date_filter_input: String,         // Input temporaire pour éditer la date
    pub(crate) progress_rx: Option<Receiver<IndexProgress>>,
    
    // Dual-mode architecture
    pub current_mode: AppMode,             // Mode actuel (Classique ou Assist Me)
    
    // Assist Me state (Mode IA)
    pub assist_me_query: String,           // Question en langage naturel
    pub assist_me_results: Vec<AssistMeSource>,  // Sources trouvées avec scores
    pub assist_me_loading: bool,           // Recherche sémantique en cours
    pub assist_me_enriching: bool,         // Enrichissement Groq en cours
    pub assist_me_retry_count: u8,         // Nombre de tentatives
    pub(crate) search_results_rx: Option<Receiver<Vec<AssistMeSource>>>,  // Channel pour résultats
    pub(crate) enrichment_rx: Option<Receiver<Vec<String>>>,              // Channel pour keywords Groq
    
    // Vector search engine (Assist Me backend)
    pub(crate) vector_engine: Option<Arc<Mutex<VectorSearchEngine>>>,
    pub vector_indexing_in_progress: Arc<AtomicBool>,
    pub vector_indexed_count: Arc<std::sync::atomic::AtomicUsize>,
    pub vector_total_chunks: Arc<std::sync::atomic::AtomicUsize>,
    pub vector_total_files: Arc<std::sync::atomic::AtomicUsize>,
    
    // Model parameters (from models_config.toml)
    pub(crate) model_min_score: f32,
    pub(crate) model_top_k: usize,
    pub(crate) model_ef_search: usize,
    
    // Fuzzy matching for Assist Me (typo tolerance)
    pub assist_me_fuzzy_enabled: bool,
    
    // Assist Me view mode (Chat vs Geek)
    pub assist_me_view_mode: AssistMeViewMode,
    pub chat_messages: Vec<ChatMessage>,
    pub chat_input: String,
    
    // Dernières sources pour questions de suivi
    pub last_context_docs: Vec<(String, String, f32)>,
    pub last_sources: Vec<AssistMeSource>,
    
    // Contrôle explicite de conversation (user décide quand nouvelle conv)
    pub assist_me_force_new_conversation: bool,
    
    // Groq LLM client for RAG responses
    pub(crate) groq_client: Option<GroqClient>,
    
    // System integration
    pub system_tray: Option<SystemTray>,
    pub scheduler: Option<Scheduler>,
    pub hotkey_manager: Option<crate::system::HotkeyManager>,
    
    // Lazy initialization flag
    pub(crate) lazy_initialized: bool,
}

impl Default for XFinderApp {
    fn default() -> Self {
        // Index dans le home dir de l'utilisateur
        let index_dir = dirs::home_dir()
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
            .join(".xfinder_index");

        // Charger la configuration (crée defaults si absent)
        // Note: Config est le seul élément chargé au démarrage (rapide ~1-5ms)
        // Le reste (DB, Tray, Hotkey) sera chargé en lazy dans update()
        let config = AppConfig::load(AppConfig::default_path())
            .unwrap_or_else(|_| AppConfig::default());

        // Utiliser les valeurs de la config
        let scan_paths = config.scan_paths.clone();
        let excluded_extensions = config.exclusions.extensions.clone();
        let excluded_patterns = config.exclusions.patterns.clone();
        let excluded_dirs = config.exclusions.dirs.clone();
        let min_ngram_size = config.indexing.min_ngram_size;
        let max_ngram_size = config.indexing.max_ngram_size;
        let max_files_to_index = config.indexing.max_files_to_index;
        let no_file_limit = config.indexing.no_file_limit;
        let results_display_limit = config.ui.results_display_limit;
        let watchdog_enabled = config.ui.watchdog_enabled;

        Self {
            search_query: String::new(),
            search_results: Vec::new(),
            raw_search_results: Vec::new(),
            search_index: None,
            database: None,  // ⚡ Lazy loaded
            file_watcher: None,
            audio_player: None,  // ⚡ Lazy loaded
            config,
            index_dir,
            scan_paths,
            index_status: IndexStatus::default(),
            indexing_in_progress: false,
            indexing_paused: Arc::new(AtomicBool::new(false)),
            error_message: None,
            assist_me_error: None,
            preview_file_path: None,
            max_files_to_index,
            no_file_limit,
            results_display_limit,
            watchdog_enabled,
            watchdog_update_count: 0,
            scan_entire_pc: false,
            // Options de recherche par défaut
            search_exact_match: false,
            search_case_sensitive: false,
            search_in_filename: true,
            search_in_path: true,
            search_fuzzy: false,
            fuzzy_distance: 1,
            // Utiliser les valeurs de config pour n-grams
            min_ngram_size,
            max_ngram_size,
            // Filtres et tri par défaut
            filter_file_type: FileTypeFilter::All,
            filter_date_after: None,
            filter_size_min: None,
            filter_size_max: None,
            sort_by: SortBy::Relevance,
            // Utiliser les exclusions de la config
            excluded_dirs,
            excluded_extensions,
            excluded_patterns,
            // UI state
            show_settings_modal: false,
            show_statistics_modal: false,
            settings_tab: SettingsTab::default(),
            new_extension_input: String::new(),
            new_pattern_input: String::new(),
            editing_date_filter: false,
            date_filter_input: String::new(),
            progress_rx: None,
            // Dual-mode architecture
            current_mode: AppMode::default(),
            // Assist Me state
            assist_me_query: String::new(),
            assist_me_results: Vec::new(),
            assist_me_loading: false,
            assist_me_enriching: false,
            assist_me_retry_count: 0,
            search_results_rx: None,
            enrichment_rx: None,
            // Vector search (lazy loaded si Assist Me activé)
            vector_engine: None,
            vector_indexing_in_progress: Arc::new(AtomicBool::new(false)),
            vector_indexed_count: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            vector_total_chunks: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            vector_total_files: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            // Model parameters (defaults, will be loaded from models_config.toml)
            model_min_score: 0.3,
            model_top_k: 10,
            model_ef_search: 200,
            // Fuzzy matching (typo tolerance) - disabled by default
            assist_me_fuzzy_enabled: false,
            // Assist Me view mode - Chat by default
            assist_me_view_mode: AssistMeViewMode::default(),
            chat_messages: Vec::new(),
            chat_input: String::new(),
            // Dernières sources pour questions de suivi
            last_context_docs: Vec::new(),
            last_sources: Vec::new(),
            // Contrôle explicite de conversation
            assist_me_force_new_conversation: false,
            // Groq LLM client (loaded from config/groq.toml)
            groq_client: GroqConfig::load()
                .map(|config| GroqClient::from_config(&config))
                .ok(),
            // System integration
            system_tray: None,  // ⚡ Lazy loaded
            scheduler: None,  // Sera initialisé après si activé dans la config
            hotkey_manager: None,  // ⚡ Lazy loaded
            lazy_initialized: false,
        }
    }
}

impl XFinderApp {
    /// Sauvegarde la configuration actuelle dans le fichier TOML
    pub fn save_config(&mut self) {
        // Synchroniser les valeurs actuelles de l'app vers la config
        self.config.scan_paths = self.scan_paths.clone();
        self.config.exclusions.extensions = self.excluded_extensions.clone();
        self.config.exclusions.patterns = self.excluded_patterns.clone();
        self.config.exclusions.dirs = self.excluded_dirs.clone();
        self.config.indexing.min_ngram_size = self.min_ngram_size;
        self.config.indexing.max_ngram_size = self.max_ngram_size;
        self.config.indexing.max_files_to_index = self.max_files_to_index;
        self.config.indexing.no_file_limit = self.no_file_limit;
        self.config.ui.results_display_limit = self.results_display_limit;
        self.config.ui.watchdog_enabled = self.watchdog_enabled;

        if let Err(e) = self.config.save(AppConfig::default_path()) {
            eprintln!("❌ Failed to save config: {}", e);
        }
    }

    /// Lazy initialization des ressources lourdes (DB, Tray, Hotkey, AudioPlayer)
    /// Appelé au premier frame d'update() pour éviter de bloquer le démarrage
    pub(crate) fn lazy_init(&mut self) {
        if self.lazy_initialized {
            return; // Déjà initialisé
        }

        // 1. Initialiser la database SQLite
        if self.database.is_none() {
            let db_path = dirs::home_dir()
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
                .join(".xfinder_index")
                .join("xfinder.db");

            self.database = Database::new(&db_path)
                .ok()
                .map(Arc::new);
        }

        // 2. Initialiser l'audio player (si nécessaire)
        if self.audio_player.is_none() {
            self.audio_player = AudioPlayer::new().ok();
        }

        // 3. Initialiser le system tray (si activé dans config)
        if self.system_tray.is_none() && self.config.system.tray_enabled {
            self.system_tray = SystemTray::new().ok();
        }

        // 4. Initialiser le hotkey manager (si activé dans config)
        if self.hotkey_manager.is_none() && self.config.system.hotkey_enabled {
            self.hotkey_manager = crate::system::HotkeyManager::new().ok();
        }

        self.lazy_initialized = true;
    }
}
