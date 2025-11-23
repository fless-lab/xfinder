// src/app.rs
// Application principale xfinder

use eframe::egui;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use crossbeam_channel::{unbounded, Receiver, Sender};

use crate::search::{FileScanner, SearchIndex, SearchResult, FileWatcher, SearchOptions};
use crate::ui::{render_main_ui, render_assist_me_ui, render_side_panel, render_top_panel, render_preview_panel, render_settings_modal, render_statistics_modal};
use crate::audio_player::AudioPlayer;
use crate::database::Database;
use crate::config::AppConfig;
use crate::system::{SystemTray, Scheduler, restore_window, hide_from_taskbar, show_in_taskbar};
use crate::vector::{VectorSearchEngine, SearchResult as VectorSearchResult};
use crate::llm::{GroqClient, GroqConfig};
use std::sync::Mutex;
use chrono::NaiveDate;

// Message de progression de l'indexation
#[derive(Debug, Clone)]
pub struct IndexProgress {
    pub indexed_count: usize,
    pub total_files: usize,
    pub current_path: String,
}

// Type de fichier pour filtrage
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTypeFilter {
    All,
    Documents,  // pdf, docx, txt, md, odt, rtf
    Images,     // jpg, png, gif, svg, bmp, webp
    Videos,     // mp4, avi, mkv, mov, wmv
    Audio,      // mp3, wav, ogg, flac, m4a
    Archives,   // zip, rar, 7z, tar, gz
    Code,       // rs, js, py, java, cpp, etc.
    Other,
}

impl FileTypeFilter {
    pub fn matches(&self, filename: &str) -> bool {
        let ext = std::path::Path::new(filename)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();

        match self {
            FileTypeFilter::All => true,
            FileTypeFilter::Documents => matches!(ext.as_str(),
                "pdf" | "docx" | "doc" | "txt" | "md" | "odt" | "rtf" | "xlsx" | "xls" | "pptx" | "ppt"),
            FileTypeFilter::Images => matches!(ext.as_str(),
                "jpg" | "jpeg" | "png" | "gif" | "svg" | "bmp" | "webp" | "ico" | "tiff"),
            FileTypeFilter::Videos => matches!(ext.as_str(),
                "mp4" | "avi" | "mkv" | "mov" | "wmv" | "flv" | "webm" | "m4v"),
            FileTypeFilter::Audio => matches!(ext.as_str(),
                "mp3" | "wav" | "ogg" | "flac" | "m4a" | "wma" | "aac"),
            FileTypeFilter::Archives => matches!(ext.as_str(),
                "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz"),
            FileTypeFilter::Code => matches!(ext.as_str(),
                "rs" | "js" | "ts" | "py" | "java" | "cpp" | "c" | "h" | "cs" | "go" | "rb" | "php" | "html" | "css" | "json" | "xml"),
            FileTypeFilter::Other => !matches!(self, FileTypeFilter::All) &&
                !FileTypeFilter::Documents.matches(filename) &&
                !FileTypeFilter::Images.matches(filename) &&
                !FileTypeFilter::Videos.matches(filename) &&
                !FileTypeFilter::Audio.matches(filename) &&
                !FileTypeFilter::Archives.matches(filename) &&
                !FileTypeFilter::Code.matches(filename),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            FileTypeFilter::All => "Tous",
            FileTypeFilter::Documents => "Documents",
            FileTypeFilter::Images => "Images",
            FileTypeFilter::Videos => "Vidéos",
            FileTypeFilter::Audio => "Audio",
            FileTypeFilter::Archives => "Archives",
            FileTypeFilter::Code => "Code",
            FileTypeFilter::Other => "Autres",
        }
    }
}

// Ordre de tri des résultats
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Relevance,    // Score Tantivy (défaut)
    NameAsc,      // A→Z
    NameDesc,     // Z→A
    DateAsc,      // Ancien → Récent
    DateDesc,     // Récent → Ancien
    SizeAsc,      // Petit → Grand
    SizeDesc,     // Grand → Petit
}

impl SortBy {
    pub fn label(&self) -> &'static str {
        match self {
            SortBy::Relevance => "Pertinence",
            SortBy::NameAsc => "Nom (A→Z)",
            SortBy::NameDesc => "Nom (Z→A)",
            SortBy::DateAsc => "Date (ancien→récent)",
            SortBy::DateDesc => "Date (récent→ancien)",
            SortBy::SizeAsc => "Taille (petit→grand)",
            SortBy::SizeDesc => "Taille (grand→petit)",
        }
    }
}

// Onglets de la fenêtre de paramètres
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Exclusions,
    General,
    System,
}

impl Default for SettingsTab {
    fn default() -> Self {
        SettingsTab::Exclusions
    }
}

// Mode de l'application (Recherche classique vs Assist Me)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    ClassicSearch,  // Mode par défaut : recherche Tantivy
    AssistMe,       // Mode IA : recherche sémantique LEANN
}

impl Default for AppMode {
    fn default() -> Self {
        AppMode::ClassicSearch
    }
}

// Source trouvée par Assist Me
#[derive(Debug, Clone)]
pub struct AssistMeSource {
    pub file_path: String,
    pub filename: String,
    pub excerpt: String,
    pub score: f32,
    pub chunk_index: usize,
}

/// Type de requête détecté pour le routage intelligent
#[derive(Debug, Clone, PartialEq)]
pub enum QueryType {
    /// Recherche d'un fichier spécifique par nom
    FileSearch(String),
    /// Question de suivi explicite (référence claire au contexte)
    ExplicitFollowup,
    /// Nouvelle recherche - sera déterminée par overlap après recherche
    NewSearch,
}

/// Résultat de l'analyse de contexte après recherche
#[derive(Debug, Clone)]
pub enum ContextDecision {
    /// Nouvelle conversation - nouveaux documents trouvés
    NewContext,
    /// Continuation - mêmes documents, enrichir avec contexte précédent
    ContinueContext,
}

// Mode d'affichage dans Assist Me
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssistMeViewMode {
    Chat,   // Mode conversationnel avec LLM (défaut)
    Geek,   // Mode technique avec chunks et scores
}

impl Default for AssistMeViewMode {
    fn default() -> Self {
        AssistMeViewMode::Chat
    }
}

// Message dans le chat Assist Me
#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
    pub sources: Vec<AssistMeSource>,
    pub timestamp: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatRole {
    User,
    Assistant,
}

pub struct XFinderApp {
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
    progress_rx: Option<Receiver<IndexProgress>>,
    // Dual-mode architecture
    pub current_mode: AppMode,             // Mode actuel (Classique ou Assist Me)
    // Assist Me state (Mode IA)
    pub assist_me_query: String,           // Question en langage naturel
    pub assist_me_results: Vec<AssistMeSource>,  // Sources trouvées avec scores
    pub assist_me_loading: bool,           // Recherche sémantique en cours
    pub assist_me_enriching: bool,         // Enrichissement Groq en cours
    pub assist_me_retry_count: u8,         // Nombre de tentatives
    search_results_rx: Option<Receiver<Vec<AssistMeSource>>>,  // Channel pour résultats
    enrichment_rx: Option<Receiver<Vec<String>>>,              // Channel pour keywords Groq
    // Vector search engine (Assist Me backend)
    vector_engine: Option<Arc<Mutex<VectorSearchEngine>>>,
    pub vector_indexing_in_progress: Arc<AtomicBool>,
    pub vector_indexed_count: Arc<std::sync::atomic::AtomicUsize>,
    pub vector_total_chunks: Arc<std::sync::atomic::AtomicUsize>,
    pub vector_total_files: Arc<std::sync::atomic::AtomicUsize>,
    // Model parameters (from models_config.toml)
    model_min_score: f32,
    model_top_k: usize,
    model_ef_search: usize,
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
    groq_client: Option<GroqClient>,
    // System integration
    pub system_tray: Option<SystemTray>,
    pub scheduler: Option<Scheduler>,
    pub hotkey_manager: Option<crate::system::HotkeyManager>,
    // Lazy initialization flag
    lazy_initialized: bool,
}

#[derive(Default)]
pub struct IndexStatus {
    pub is_ready: bool,
    pub file_count: usize,
    pub last_update: Option<String>,
    pub indexed_path: Option<String>,
    pub current_indexed: usize,
    pub total_to_index: usize,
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
    pub fn load_index(&mut self) {
        match SearchIndex::new(&self.index_dir, self.min_ngram_size, self.max_ngram_size) {
            Ok(index) => {
                self.search_index = Some(index);
                self.index_status.is_ready = true;
                // Ne pas effacer error_message ici pour garder le message de succès
            }
            Err(e) => {
                self.error_message = Some(format!("Erreur chargement index: {}", e));
                self.index_status.is_ready = false;
            }
        }
    }

    /// Lazy initialization des ressources lourdes (DB, Tray, Hotkey, AudioPlayer)
    /// Appelé au premier frame d'update() pour éviter de bloquer le démarrage
    fn lazy_init(&mut self) {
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

    /// Initialise le système d'indexation sémantique (Assist Me)
    /// Appelé à la demande quand l'utilisateur active le mode Assist Me
    /// Initialise le système de recherche vectorielle (Assist Me)  
    /// Appelé à la demande quand l'utilisateur active le mode Assist Me
    pub fn init_vector_search(&mut self) {
        println!("🔧 init_vector_search() called");

        // Si déjà initialisé, ne rien faire
        if self.vector_engine.is_some() {
            println!("ℹ️  Vector search already initialized, skipping");
            return;
        }

        // Vérifier si Assist Me est activé
        if !self.config.assist_me.enabled {
            println!("⚠️  Assist Me is DISABLED in config (assist_me.enabled = false)");
            println!("💡 Enabling it automatically for this session...");
            self.config.assist_me.enabled = true;
        }

        // Charger la configuration des modèles (models/models_config.toml)
        // Les modèles doivent être dans le même dossier que l'exécutable
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));

        let models_dir = exe_dir.join(&self.config.assist_me.models_dir);
        let models_config_path = models_dir.join("models_config.toml");
        
        println!("📂 Loading models config from: {}", models_config_path.display());
        
        let (model_path, tokenizer_path, model_name, dimension) = match crate::config::models::ModelsConfig::load(&models_config_path) {
            Ok(models_config) => {
                if let Some(model_def) = models_config.get_active_model() {
                    println!("🎯 Active model found: {} (dim={})", model_def.name, model_def.dimension);

                    // Load and validate model-specific search parameters
                    self.model_min_score = model_def.min_score;
                    self.model_top_k = model_def.top_k;
                    self.model_ef_search = model_def.ef_search;

                    // Validate parameters
                    if self.model_min_score < 0.0 || self.model_min_score > 1.0 {
                        let err = format!("❌ Invalid min_score={} (must be between 0.0 and 1.0)", self.model_min_score);
                        eprintln!("{}", err);
                        self.assist_me_error = Some(err);
                        return;
                    }
                    if self.model_top_k == 0 || self.model_top_k > 1000 {
                        let err = format!("❌ Invalid top_k={} (must be between 1 and 1000)", self.model_top_k);
                        eprintln!("{}", err);
                        self.assist_me_error = Some(err);
                        return;
                    }
                    if self.model_ef_search == 0 || self.model_ef_search > 10000 {
                        let err = format!("❌ Invalid ef_search={} (must be between 1 and 10000)", self.model_ef_search);
                        eprintln!("{}", err);
                        self.assist_me_error = Some(err);
                        return;
                    }

                    println!("   ✅ Search params: min_score={}, top_k={}, ef_search={}",
                             self.model_min_score, self.model_top_k, self.model_ef_search);

                    let model_dir = models_dir.join(&model_def.path.replace("models/", "")); // Handle potential prefix

                    (
                        model_dir.join(&model_def.model_file),
                        model_dir.join(&model_def.tokenizer_file),
                        model_def.name.clone(),
                        model_def.dimension
                    )
                } else {
                    let err = format!("❌ Active model '{}' not found in definitions", models_config.active.model);
                    eprintln!("{}", err);
                    self.assist_me_error = Some(err);
                    return;
                }
            },
            Err(e) => {
                // Fallback si le fichier n'existe pas (pour compatibilité ou premier lancement)
                println!("⚠️  Could not load models_config.toml: {}", e);
                println!("   Falling back to default config settings...");
                
                let model_name = &self.config.assist_me.model_name;
                let model_dir = models_dir.join(model_name);
                (
                    model_dir.join("model.onnx"),
                    model_dir.join("tokenizer.json"),
                    model_name.clone(),
                    384 // Default assumption
                )
            }
        };

        let index_path = dirs::home_dir()
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
            .join(".xfinder_index")
            .join("hnsw_index.bin");

        println!("📍 ONNX model: {}", model_path.display());
        println!("📍 Tokenizer: {}", tokenizer_path.display());
        println!("📍 HNSW index: {}", index_path.display());

        // Vérifier que le modèle ONNX et le tokenizer existent
        if !model_path.exists() {
            let err = format!("❌ ONNX model file not found: {}\n   Please ensure the model is downloaded correctly.", model_path.display());
            eprintln!("{}", err);
            self.assist_me_error = Some(err);
            return;
        }
        if !tokenizer_path.exists() {
            let err = format!("❌ Tokenizer file not found: {}\n   Please ensure the tokenizer is downloaded correctly.", tokenizer_path.display());
            eprintln!("{}", err);
            self.assist_me_error = Some(err);
            return;
        }

        // Créer le VectorSearchEngine
        println!("🔄 Creating VectorSearchEngine...");
        match self.database.as_ref() {
            Some(db) => {
                match VectorSearchEngine::new(
                    model_path,
                    tokenizer_path,
                    &model_name,
                    dimension, // Pass explicit dimension
                    index_path,
                    Arc::clone(db),
                ) {
                    Ok(engine) => {
                        println!("✅ VectorSearchEngine created successfully!");
                        self.vector_engine = Some(Arc::new(Mutex::new(engine)));
                        self.assist_me_error = Some(format!("✅ Prêt (Modèle: {})", model_name));
                        println!("✅ ✅ ✅ Vector search system initialized!");
                    }
                    Err(e) => {
                        self.assist_me_error = Some(format!("❌ Erreur VectorSearchEngine: {}", e));
                        eprintln!("❌ Failed to create VectorSearchEngine: {}", e);
                        eprintln!("   Details: {:?}", e);
                    }
                }
            }
            None => {
                self.assist_me_error = Some("❌ Database non initialisée".to_string());
                eprintln!("❌ Database not initialized");
            }
        }
    }

    /// Démarre l'indexation sémantique des fichiers configurés
    /// Démarre l'indexation vectorielle des fichiers configurés
    pub fn start_vector_indexing(&mut self) {
        println!("🚀 start_vector_indexing() called");

        // Initialiser le système vectoriel si pas encore fait
        if self.vector_engine.is_none() {
            println!("⚙️  Vector system not initialized, calling init_vector_search()...");
            self.init_vector_search();
        }

        // Vérifier que le système est bien initialisé
        if self.vector_engine.is_none() {
            self.assist_me_error = Some("❌ Système vectoriel non disponible".to_string());
            eprintln!("❌ Vector system not available after init");
            return;
        }

        // Éviter de lancer plusieurs indexations simultanées
        if self.vector_indexing_in_progress.load(Ordering::Relaxed) {
            println!("⚠️  Indexation already in progress, skipping");
            return;
        }

        self.vector_indexing_in_progress.store(true, Ordering::Relaxed);
        self.vector_indexed_count.store(0, Ordering::Relaxed);
        self.vector_total_chunks.store(0, Ordering::Relaxed);
        self.vector_total_files.store(0, Ordering::Relaxed);
        self.assist_me_error = Some("🚀 Scan des fichiers en cours...".to_string());
        println!("✅ Starting vector indexing...");

        // Collecter les fichiers à indexer
        use crate::search::FileScanner;
        let scanner = FileScanner::new();

        let scan_paths = self.scan_paths.clone();
        let excluded_extensions = self.excluded_extensions.clone();
        let excluded_patterns = self.excluded_patterns.clone();
        let excluded_dirs = self.excluded_dirs.clone();

        // Cloner le vector_engine pour le thread
        let vector_engine = self.vector_engine.as_ref().unwrap().clone();
        let database = self.database.clone();

        // Cloner les Arc pour communiquer avec l'UI
        let indexing_flag = self.vector_indexing_in_progress.clone();
        let indexed_count = self.vector_indexed_count.clone();
        let total_chunks_arc = self.vector_total_chunks.clone();
        let total_files_arc = self.vector_total_files.clone();

        // Lancer dans un thread séparé pour ne pas bloquer l'UI
        std::thread::spawn(move || {
            println!("📂 Scanning {} paths for vector indexing...", scan_paths.len());

            // === PHASE 1: Scanner TOUS les fichiers d'abord pour avoir le total ===
            let mut all_files: Vec<String> = Vec::new();

            for (idx, path_str) in scan_paths.iter().enumerate() {
                let scan_path = PathBuf::from(path_str);
                println!("📁 [{}/{}] Scanning: {}", idx + 1, scan_paths.len(), path_str);

                if !scan_path.exists() {
                    eprintln!("❌ Path does not exist: {}", path_str);
                    continue;
                }

                // Scanner les fichiers
                match scanner.scan_directory(
                    &scan_path,
                    usize::MAX,  // Pas de limite
                    &excluded_extensions,
                    &excluded_patterns,
                    &excluded_dirs
                ) {
                    Ok(files) => {
                        println!("✅ Found {} files in {}", files.len(), path_str);
                        for file_entry in files {
                            all_files.push(file_entry.path);
                        }
                    }
                    Err(e) => {
                        eprintln!("❌ Failed to scan {}: {}", path_str, e);
                    }
                }
            }

            // Stocker le total pour l'UI
            let total_to_index = all_files.len();
            total_files_arc.store(total_to_index, Ordering::Relaxed);
            println!("📊 Total files to index: {}", total_to_index);

            // === PHASE 2: Indexer les fichiers avec progression ===
            let mut indexed_files = 0usize;
            let mut total_chunks = 0usize;

            for (idx, file_path) in all_files.iter().enumerate() {
                // Lire le contenu du fichier (avec support PDF/DOCX)
                match crate::extractors::extract_text_from_file(file_path) {
                    Ok(content) => {
                        // Générer file_id unique
                        let file_id = blake3::hash(file_path.as_bytes()).to_hex();
                        let file_id_num: i64 = file_id[..16].bytes()
                            .fold(0i64, |acc, b| acc.wrapping_mul(31).wrapping_add(b as i64));

                        // Save mapping file_id → path dans database
                        if let Some(ref db) = database {
                            let _ = db.upsert_semantic_file_mapping(file_id_num, file_path);
                        }

                        // Indexer le fichier
                        match vector_engine.lock().unwrap().index_file(file_id_num, &content) {
                            Ok(chunk_count) => {
                                total_chunks += chunk_count;
                                indexed_files += 1;

                                // Mettre à jour l'UI en temps réel
                                indexed_count.store(indexed_files, Ordering::Relaxed);
                                total_chunks_arc.store(total_chunks, Ordering::Relaxed);

                                if indexed_files % 10 == 0 || idx == total_to_index - 1 {
                                    let progress = (indexed_files as f32 / total_to_index as f32) * 100.0;
                                    println!("📊 [{:.1}%] Indexed {}/{} files ({} chunks)...",
                                             progress, indexed_files, total_to_index, total_chunks);
                                }
                            }
                            Err(e) => {
                                eprintln!("❌ Failed to index {}: {}", file_path, e);
                            }
                        }
                    }
                    Err(_) => {
                        // Fichier binaire ou erreur de lecture, skip silencieusement
                    }
                }

                // Yield régulièrement pour laisser respirer le thread UI
                // et éviter de monopoliser le CPU
                if idx % 5 == 0 {
                    std::thread::yield_now();
                }
            }

            println!("✅ Indexation terminée: {} fichiers, {} chunks", indexed_files, total_chunks);

            // Sauvegarder l'index HNSW
            if let Err(e) = vector_engine.lock().unwrap().save() {
                eprintln!("❌ Failed to save HNSW index: {}", e);
            } else {
                println!("💾 HNSW index saved successfully");
            }

            // Marquer l'indexation comme terminée pour l'UI
            indexing_flag.store(false, Ordering::Relaxed);
            println!("✅ Indexation flag set to false - UI should update");
        });
    }

    /// Vérifie si le système vectoriel est initialisé
    pub fn is_vector_initialized(&self) -> bool {
        self.vector_engine.is_some()
    }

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

        // Sauvegarder dans le fichier
        if let Err(e) = self.config.save(AppConfig::default_path()) {
            eprintln!("Erreur sauvegarde config: {}", e);
        }
    }

    // Lance une nouvelle indexation dans un thread séparé (pas de freeze UI)
    pub fn start_indexing(&mut self, clear_existing: bool) {
        if self.indexing_in_progress {
            return; // Déjà en cours
        }

        self.indexing_in_progress = true;
        self.error_message = None;
        self.index_status.current_indexed = 0;
        self.index_status.total_to_index = 0;

        // CRITIQUE: Fermer l'ancien index AVANT de le supprimer
        // Sinon les fichiers restent verrouillés et delete_completely() échoue
        if clear_existing {
            self.search_index = None; // Drop l'ancien index pour libérer les fichiers
            self.file_watcher = None; // Fermer le watchdog aussi
            self.index_status.is_ready = false;
        }

        // Ne charger l'index existant QUE si on fait un refresh (pas une nouvelle indexation)
        if self.search_index.is_none() && !clear_existing {
            self.load_index();
        }

        // Vérifier que tous les chemins existent
        for path_str in &self.scan_paths {
            let path = PathBuf::from(path_str);
            if !path.exists() {
                self.error_message = Some(format!("Dossier inexistant: {}", path_str));
                self.indexing_in_progress = false;
                return;
            }
        }

        // Cloner les données nécessaires pour le thread
        let index_dir = self.index_dir.clone();
        let scan_paths = self.scan_paths.clone();
        let max_files = if self.no_file_limit {
            usize::MAX
        } else {
            self.max_files_to_index
        };
        let min_ngram_size = self.min_ngram_size;
        let max_ngram_size = self.max_ngram_size;
        // Cloner les exclusions pour le thread
        let excluded_extensions = self.excluded_extensions.clone();
        let excluded_patterns = self.excluded_patterns.clone();
        let excluded_dirs = self.excluded_dirs.clone();
        // Cloner la database pour le thread
        let database = self.database.clone();
        // Cloner le flag de pause pour le thread
        let indexing_paused = self.indexing_paused.clone();

        // Créer le channel de progression
        let (progress_tx, progress_rx) = unbounded::<IndexProgress>();
        self.progress_rx = Some(progress_rx);

        // Réinitialiser la pause au début de l'indexation
        self.indexing_paused.store(false, Ordering::Relaxed);

        // Lancer l'indexation dans un thread séparé
        std::thread::spawn(move || {
            // Effacer complètement si demandé (pour forcer nouveau schéma/tokenizer)
            if clear_existing {
                let _ = SearchIndex::delete_completely(&index_dir);
            }

            // Charger l'index (nouveau schéma si on a effacé)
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

            // Scanner chaque dossier
            for path_str in &scan_paths {
                let scan_path = PathBuf::from(path_str);

                if let Ok(files) = scanner.scan_directory(
                    &scan_path,
                    files_per_path,
                    &excluded_extensions,
                    &excluded_patterns,
                    &excluded_dirs
                ) {
                    let total_files = files.len();

                    for (i, file) in files.iter().enumerate() {
                        // Vérifier si l'indexation est en pause
                        while indexing_paused.load(Ordering::Relaxed) {
                            std::thread::sleep(std::time::Duration::from_millis(100));
                        }

                        // Yield tous les 1000 fichiers pour ne pas monopoliser le CPU
                        if i % 1000 == 0 && i > 0 {
                            std::thread::yield_now();
                        }

                        if index.add_file(&mut writer, &file.path, &file.filename).is_ok() {
                            total_indexed += 1;

                            // Collecter métadonnées pour SQLite
                            if let Some(ref db) = database {
                                if let Ok(metadata) = std::fs::metadata(&file.path) {
                                    let now = chrono::Utc::now().timestamp();
                                    let file_record = crate::database::queries::FileRecord {
                                        id: format!("{:x}", file.path.as_bytes().iter().fold(0u64, |acc, &b| acc.wrapping_mul(31).wrapping_add(b as u64))),
                                        path: file.path.clone(),
                                        filename: file.filename.clone(),
                                        extension: std::path::Path::new(&file.path)
                                            .extension()
                                            .and_then(|s| s.to_str())
                                            .map(|s| format!(".{}", s)),
                                        size: metadata.len(),
                                        modified: metadata.modified()
                                            .ok()
                                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                            .map(|d| d.as_secs() as i64)
                                            .unwrap_or(now),
                                        created: metadata.created()
                                            .ok()
                                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                            .map(|d| d.as_secs() as i64)
                                            .unwrap_or(now),
                                        hash: crate::hash::hash_file_fast(std::path::Path::new(&file.path)).ok(),
                                        indexed_at: now,
                                    };
                                    db_batch.push(file_record);

                                    // Batch insert tous les 5000 fichiers (optimisé)
                                    if db_batch.len() >= 5000 {
                                        let _ = db.batch_upsert_files(&db_batch);
                                        db_batch.clear();
                                    }
                                }
                            }

                            // Envoyer progression à chaque fichier pour une barre fluide
                            // Le channel unbounded est non-bloquant et l'UI prend la dernière valeur
                            let _ = progress_tx.send(IndexProgress {
                                indexed_count: total_indexed,
                                total_files,
                                current_path: file.filename.clone(),
                            });
                        }
                    }
                }
            }

            // Flush dernier batch SQLite
            if !db_batch.is_empty() {
                if let Some(ref db) = database {
                    let _ = db.batch_upsert_files(&db_batch);
                }
            }

            // Commit final
            let _ = writer.commit();

            // Envoyer progression finale
            let _ = progress_tx.send(IndexProgress {
                indexed_count: total_indexed,
                total_files: total_indexed,
                current_path: "Termine".to_string(),
            });
        });
    }

    // Rafraîchit l'index actuel (ajoute nouveaux fichiers par-dessus)
    pub fn refresh_index(&mut self) {
        self.start_indexing(false);
    }

    // Met en pause l'indexation en cours
    pub fn pause_indexing(&mut self) {
        if self.indexing_in_progress {
            self.indexing_paused.store(true, Ordering::Relaxed);
        }
    }

    // Reprend l'indexation en pause
    pub fn resume_indexing(&mut self) {
        if self.indexing_in_progress {
            self.indexing_paused.store(false, Ordering::Relaxed);
        }
    }

    // Vérifie si l'indexation est en pause
    pub fn is_indexing_paused(&self) -> bool {
        self.indexing_paused.load(Ordering::Relaxed)
    }

    // Vérifie si les chemins à indexer sont différents des derniers indexés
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

    // Activer le scan de tout le PC (tous les lecteurs)
    pub fn enable_scan_entire_pc(&mut self) {
        self.scan_entire_pc = true;
        self.scan_paths.clear();

        // Détecter tous les lecteurs Windows (A: à Z:)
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

        // Remettre le dossier par défaut
        if let Some(downloads) = dirs::download_dir() {
            self.scan_paths.push(downloads.to_string_lossy().to_string());
        }
        self.save_config();
    }

    pub fn perform_search(&mut self) {
        if self.search_query.trim().is_empty() {
            self.search_results.clear();
            self.raw_search_results.clear();
            return;
        }

        if let Some(ref index) = self.search_index {
            // Construire les options de recherche
            let options = SearchOptions {
                exact_match: self.search_exact_match,
                case_sensitive: self.search_case_sensitive,
                search_in_filename: self.search_in_filename,
                search_in_path: self.search_in_path,
                fuzzy_search: self.search_fuzzy,
                fuzzy_distance: self.fuzzy_distance,
            };

            // Cherche jusqu'à 10000 résultats pour infinite scroll
            match index.search(&self.search_query, 10000, options) {
                Ok(results) => {
                    // Stocker les résultats bruts de Tantivy
                    self.raw_search_results = results;
                    self.results_display_limit = 50; // Reset à 50
                    // Appliquer les filtres et le tri (copie depuis raw_search_results)
                    self.apply_filters_and_sort();
                    // Ne pas effacer error_message pour garder les infos d'indexation
                }
                Err(e) => {
                    self.error_message = Some(format!("Erreur recherche: {}", e));
                    self.search_results.clear();
                    self.raw_search_results.clear();
                }
            }
        } else {
            // Index pas chargé - essayer de le charger
            self.load_index();
            if self.search_index.is_some() {
                // Retry la recherche après chargement
                self.perform_search();
                return;
            }
            self.error_message =
                Some("Index non charge. Lancez une indexation d'abord.".to_string());
        }
    }

    // Applique les filtres et le tri sur les résultats de recherche
    pub fn apply_filters_and_sort(&mut self) {
        // Toujours partir d'une copie fraîche des résultats bruts de Tantivy
        // Cela permet de changer de filtre sans perdre les résultats originaux
        self.search_results = self.raw_search_results.clone();

        // 1. Filtrer par type de fichier
        if self.filter_file_type != FileTypeFilter::All {
            self.search_results.retain(|result| {
                self.filter_file_type.matches(&result.filename)
            });
        }

        // 2. Filtrer par date (après une certaine date)
        if let Some(ref date_after) = self.filter_date_after {
            self.search_results.retain(|result| {
                if let Some(ref modified_str) = result.modified {
                    // Parse la date au format "YYYY-MM-DD HH:MM:SS"
                    if let Some(date_part) = modified_str.split(' ').next() {
                        if let Ok(file_date) = chrono::NaiveDate::parse_from_str(date_part, "%Y-%m-%d") {
                            return file_date >= *date_after;
                        }
                    }
                }
                // Garder si pas de date de modification ou erreur de parsing
                true
            });
        }

        // 3. Filtrer par taille
        if let Some(min_size) = self.filter_size_min {
            self.search_results.retain(|result| result.size_bytes >= min_size);
        }
        if let Some(max_size) = self.filter_size_max {
            self.search_results.retain(|result| result.size_bytes <= max_size);
        }

        // 4. Trier les résultats
        match self.sort_by {
            SortBy::Relevance => {
                // Déjà trié par score de Tantivy
            },
            SortBy::NameAsc => {
                self.search_results.sort_by(|a, b| a.filename.to_lowercase().cmp(&b.filename.to_lowercase()));
            },
            SortBy::NameDesc => {
                self.search_results.sort_by(|a, b| b.filename.to_lowercase().cmp(&a.filename.to_lowercase()));
            },
            SortBy::DateAsc => {
                self.search_results.sort_by(|a, b| {
                    match (&a.modified, &b.modified) {
                        (Some(d1), Some(d2)) => d1.cmp(d2),
                        (Some(_), None) => std::cmp::Ordering::Less,
                        (None, Some(_)) => std::cmp::Ordering::Greater,
                        (None, None) => std::cmp::Ordering::Equal,
                    }
                });
            },
            SortBy::DateDesc => {
                self.search_results.sort_by(|a, b| {
                    match (&a.modified, &b.modified) {
                        (Some(d1), Some(d2)) => d2.cmp(d1),
                        (Some(_), None) => std::cmp::Ordering::Less,
                        (None, Some(_)) => std::cmp::Ordering::Greater,
                        (None, None) => std::cmp::Ordering::Equal,
                    }
                });
            },
            SortBy::SizeAsc => {
                self.search_results.sort_by(|a, b| a.size_bytes.cmp(&b.size_bytes));
            },
            SortBy::SizeDesc => {
                self.search_results.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
            },
        }
    }

    pub fn load_more_results(&mut self) {
        self.results_display_limit += 50;
    }

    // Active le watchdog sur tous les dossiers surveillés
    pub fn enable_watchdog(&mut self) {
        if self.watchdog_enabled {
            return; // Déjà activé
        }

        match FileWatcher::new() {
            Ok(mut watcher) => {
                // Surveiller tous les dossiers
                for path_str in &self.scan_paths {
                    let path = PathBuf::from(path_str);
                    if path.exists() {
                        if let Err(e) = watcher.watch_path(&path) {
                            self.error_message = Some(format!("Erreur watchdog {}: {}", path_str, e));
                            return;
                        }
                    }
                }

                self.file_watcher = Some(watcher);
                self.watchdog_enabled = true;
                self.save_config();
                self.error_message = Some(format!("Watchdog active sur {} dossiers", self.scan_paths.len()));
            }
            Err(e) => {
                self.error_message = Some(format!("Erreur init watchdog: {}", e));
            }
        }
    }

    // Désactive le watchdog
    pub fn disable_watchdog(&mut self) {
        self.file_watcher = None;
        self.watchdog_enabled = false;
        self.save_config();
        self.error_message = Some("Watchdog desactive".to_string());
    }

    // Appliquer les changements du watchdog à l'index
    // Appelé à chaque frame pour low latency
    pub fn process_watchdog_events(&mut self) {
        if !self.watchdog_enabled {
            return;
        }

        if let Some(ref watcher) = self.file_watcher {
            if let Some(ref index) = self.search_index {
                match watcher.apply_events_batch(
                    index,
                    self.database.as_ref(),
                    &self.excluded_extensions,
                    &self.excluded_patterns,
                    &self.excluded_dirs
                ) {
                    Ok(count) if count > 0 => {
                        self.watchdog_update_count += count;
                        self.index_status.file_count += count; // Approximatif
                    }
                    Err(e) => {
                        self.error_message = Some(format!("Erreur watchdog: {}", e));
                    }
                    _ => {}
                }
            }
        }
    }

    // Traiter les messages de progression de l'indexation
    fn process_tray_events(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(ref tray) = self.system_tray {
            use crate::system::tray::TrayEvent;
            for event in tray.poll_events() {
                match event {
                    TrayEvent::Show => {
                        // La fenêtre a déjà été restaurée par le thread du tray
                        ctx.request_repaint();
                    }
                    TrayEvent::StartIndexing => {
                        // Lancer l'indexation
                        if !self.indexing_in_progress {
                            self.start_indexing(true);
                        }
                    }
                    TrayEvent::Settings => {
                        // La fenêtre a déjà été restaurée par le thread du tray
                        // Il faut juste ouvrir le modal
                        self.show_settings_modal = true;
                        ctx.request_repaint();
                    }
                    TrayEvent::Quit => {
                        // Quitter l'application vraiment (forcer la fermeture)
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        std::process::exit(0);
                    }
                }
            }
        }
    }

    fn process_indexing_progress(&mut self) {
        let mut is_done = false;
        let mut final_count = 0;

        if let Some(ref rx) = self.progress_rx {
            while let Ok(progress) = rx.try_recv() {
                self.index_status.current_indexed = progress.indexed_count;
                self.index_status.total_to_index = progress.total_files;

                // Si terminé
                if progress.current_path == "Termine" {
                    is_done = true;
                    final_count = progress.indexed_count;
                }
            }
        }

        if is_done {
            self.indexing_in_progress = false;
            self.index_status.file_count = final_count;
            self.index_status.last_update = Some(
                chrono::Local::now()
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string(),
            );
            self.index_status.indexed_path = Some(self.scan_paths.join(", "));
            self.error_message = Some(format!(
                "{} fichiers indexes depuis {} dossiers",
                final_count,
                self.scan_paths.len()
            ));
            self.progress_rx = None;

            // Recharger le nouvel index créé par le thread
            self.load_index();
        }
    }

    /// Traiter les statistiques d'indexation sémantique/vectorielle
    fn process_semantic_indexing_stats(&mut self) {
        // Pour l'instant, cette méthode est un stub
        // TODO: Implémenter le suivi de progression de l'indexation vectorielle
        // via un channel si nécessaire
    }

    /// Effectue une recherche vectorielle (Assist Me) avec Tantivy en parallèle
    pub fn perform_vector_search(&mut self) {
        println!("🔎 perform_vector_search() called with query: '{}'", self.assist_me_query);

        // Reset retry count pour une nouvelle recherche utilisateur
        self.assist_me_retry_count = 0;
        self.assist_me_enriching = false;

        // Vérifier qu'il y a une query
        if self.assist_me_query.trim().is_empty() {
            println!("   ⚠️ Query is empty, aborting");
            return;
        }

        // Vérifier que le système vectoriel est initialisé
        if self.vector_engine.is_none() {
            println!("   ❌ Vector engine not initialized");
            self.assist_me_error = Some("❌ Système vectoriel non initialisé. Cliquez sur 'Démarrer l'indexation'.".to_string());
            return;
        }

        println!("   ✅ Starting hybrid search (semantic + keyword)...");
        self.assist_me_loading = true;
        self.assist_me_results.clear();

        // 1. EXTRACTION DES MOTS-CLÉS pour Tantivy
        let keywords = Self::extract_keywords(&self.assist_me_query);

        // 2. RECHERCHE TANTIVY (synchrone, très rapide <10ms)
        // Trouve les fichiers par nom/chemin correspondant aux mots-clés
        let mut tantivy_files: std::collections::HashSet<String> = std::collections::HashSet::new();

        if let Some(ref search_index) = self.search_index {
            for keyword in &keywords {
                let options = SearchOptions {
                    search_in_filename: true,
                    search_in_path: true,
                    fuzzy_search: keyword.len() >= 4, // Fuzzy pour mots de 4+ lettres
                    fuzzy_distance: 1,
                    ..Default::default()
                };

                if let Ok(results) = search_index.search(keyword, 20, options) {
                    for result in results {
                        println!("📂 Tantivy found: {} (keyword: {})", result.filename, keyword);
                        tantivy_files.insert(result.path.to_lowercase());
                    }
                }
            }
            println!("📂 Tantivy found {} unique files for keywords {:?}", tantivy_files.len(), keywords);
        }

        let query = self.assist_me_query.clone();
        let vector_engine = self.vector_engine.as_ref().unwrap().clone();
        let database = self.database.clone();
        let top_k = self.model_top_k;
        let ef_search = self.model_ef_search;
        let min_score = self.model_min_score;
        let fuzzy_enabled = self.assist_me_fuzzy_enabled;

        // Créer un channel pour recevoir les résultats
        let (tx, rx) = unbounded::<Vec<AssistMeSource>>();
        self.search_results_rx = Some(rx);

        // 3. LANCER LA RECHERCHE SÉMANTIQUE dans un thread séparé
        std::thread::spawn(move || {
            println!("🔍 Searching for: '{}' (top_k={}, ef_search={}, min_score={}, fuzzy={})",
                     query, top_k, ef_search, min_score, fuzzy_enabled);

            match vector_engine.lock().unwrap().search(&query, top_k, ef_search, min_score, fuzzy_enabled) {
                Ok(results) => {
                    println!("✅ Semantic search found {} results", results.len());

                    let mut sources = Vec::new();

                    for result in results {
                        // Récupérer le vrai chemin du fichier depuis database
                        let (file_path, filename) = match database.as_ref().and_then(|db| {
                            db.with_conn(|conn| crate::database::queries::get_path_by_file_id(conn, result.file_id)).ok().flatten()
                        }) {
                            Some(path) => {
                                let filename = std::path::Path::new(&path)
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("Unknown")
                                    .to_string();
                                (path, filename)
                            }
                            None => {
                                // Fallback si le mapping n'existe pas ou pas de DB
                                (format!("file_{}.txt", result.file_id), format!("Document_{}", result.file_id))
                            }
                        };

                        // Récupérer le vrai texte du chunk depuis database
                        let excerpt = match database.as_ref().and_then(|db| {
                            db.with_conn(|conn| crate::database::queries::get_chunk_by_id(conn, result.chunk_id)).ok().flatten()
                        }) {
                            Some(chunk) => {
                                // Limiter la longueur de l'excerpt à 200 caractères (UTF-8 safe)
                                let text = &chunk.text;
                                if text.chars().count() > 200 {
                                    format!("{}...", text.chars().take(200).collect::<String>())
                                } else {
                                    text.clone()
                                }
                            }
                            None => {
                                // Fallback: utiliser le texte du résultat
                                result.text.clone()
                            }
                        };

                        // 4. BOOST: Si le fichier a été trouvé par Tantivy → boost le score
                        let file_path_lower = file_path.to_lowercase();
                        let tantivy_boost = if tantivy_files.contains(&file_path_lower) {
                            println!("⬆️ Boosting {} (found by Tantivy)", filename);
                            0.15 // +15% de score pour les fichiers trouvés par Tantivy
                        } else {
                            0.0
                        };

                        let final_score = (result.score + tantivy_boost).min(1.0);

                        sources.push(AssistMeSource {
                            file_path,
                            filename,
                            excerpt,
                            score: final_score,
                            chunk_index: (result.chunk_id % 1_000_000) as usize,
                        });
                    }

                    // 5. TOUJOURS ajouter les fichiers Tantivy qui ne sont pas dans les résultats sémantiques
                    // Cela garantit que les fichiers avec noms pertinents sont inclus
                    if !tantivy_files.is_empty() {
                        println!("📂 Vérification de {} fichiers Tantivy...", tantivy_files.len());

                        // Fichiers déjà présents (normaliser les paths)
                        let present_files: std::collections::HashSet<String> = sources.iter()
                            .map(|s| s.file_path.to_lowercase().replace('\\', "/"))
                            .collect();

                        // Chercher les chunks des fichiers Tantivy non présents
                        for tantivy_path in &tantivy_files {
                            let normalized_tantivy = tantivy_path.replace('\\', "/");

                            // Vérifier si ce fichier n'est pas déjà dans les résultats
                            let already_present = present_files.iter()
                                .any(|p| p.contains(&normalized_tantivy) || normalized_tantivy.contains(p));

                            if !already_present {
                                println!("📂 Tantivy file not in semantic results: {}", tantivy_path);

                                // Récupérer le file_id depuis la DB (essayer plusieurs variantes de path)
                                if let Some(ref db) = database {
                                    // Essayer le path original
                                    let file_id = db.with_conn(|conn| {
                                        crate::database::queries::get_file_id_by_path(conn, tantivy_path)
                                    }).ok().flatten();

                                    if let Some(file_id) = file_id {
                                        // Récupérer les chunks de ce fichier
                                        if let Ok(chunks) = db.with_conn(|conn| {
                                            crate::database::queries::get_chunks_by_file_id(conn, file_id)
                                        }) {
                                            if let Some(first_chunk) = chunks.first() {
                                                let filename = std::path::Path::new(tantivy_path)
                                                    .file_name()
                                                    .and_then(|n| n.to_str())
                                                    .unwrap_or("Unknown")
                                                    .to_string();

                                                let excerpt = if first_chunk.text.chars().count() > 200 {
                                                    format!("{}...", first_chunk.text.chars().take(200).collect::<String>())
                                                } else {
                                                    first_chunk.text.clone()
                                                };

                                                // Score plus élevé car c'est un match de nom de fichier!
                                                println!("➕ Adding Tantivy keyword-match file: {} (score: 0.50)", filename);
                                                sources.push(AssistMeSource {
                                                    file_path: tantivy_path.clone(),
                                                    filename,
                                                    excerpt,
                                                    score: 0.50, // Score plus élevé pour keyword match
                                                    chunk_index: 0,
                                                });
                                            }
                                        }
                                    } else {
                                        println!("⚠️ File not found in DB: {}", tantivy_path);
                                    }
                                }
                            }
                        }
                    }

                    // Re-trier par score décroissant après boost
                    sources.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));

                    // Limiter aux top_k
                    sources.truncate(top_k);

                    println!("✅ Final hybrid results: {} sources", sources.len());

                    // Envoyer les résultats au thread UI
                    if let Err(e) = tx.send(sources) {
                        eprintln!("❌ Failed to send search results: {}", e);
                    }
                }
                Err(e) => {
                    eprintln!("❌ Vector search error: {}", e);
                    // Envoyer un vec vide pour signaler la fin
                    let _ = tx.send(Vec::new());
                }
            }
        });
    }

    /// Analyse intelligente de la requête pour déterminer la stratégie
    fn analyze_query(query: &str, last_sources: &[AssistMeSource], has_context: bool) -> QueryType {
        let query_lower = query.to_lowercase();
        let word_count = query.split_whitespace().count();

        // 1. DÉTECTION DE FICHIER SPÉCIFIQUE
        // Patterns : "resume moi PB_23_24.pdf", "c'est quoi le fichier X", "parle moi de X.docx"
        let file_extensions = [".pdf", ".docx", ".doc", ".xlsx", ".pptx", ".txt", ".md"];

        // Chercher si la query mentionne un fichier connu dans les sources précédentes
        for source in last_sources {
            let filename_lower = source.filename.to_lowercase();
            let filename_no_ext = filename_lower
                .rsplit('.')
                .last()
                .unwrap_or(&filename_lower);

            // Match partiel du nom de fichier (sans extension)
            let base_name: String = source.filename
                .chars()
                .take_while(|c| *c != '.')
                .collect::<String>()
                .to_lowercase();

            // Vérifier si la query mentionne ce fichier
            if query_lower.contains(&filename_lower)
                || query_lower.contains(&base_name)
                || (base_name.len() > 5 && query_lower.contains(&base_name[..base_name.len().min(15)])) {
                println!("📎 Fichier détecté dans query: {}", source.filename);
                return QueryType::FileSearch(source.file_path.clone());
            }
        }

        // Chercher si la query contient une extension de fichier
        for ext in &file_extensions {
            if query_lower.contains(ext) {
                // Extraire le nom du fichier mentionné
                if let Some(start) = query_lower.find(|c: char| c.is_alphanumeric() || c == '_') {
                    let potential_name: String = query_lower[start..]
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.' || *c == '-')
                        .collect();
                    if potential_name.contains(ext) {
                        println!("📎 Extension fichier détectée: {}", potential_name);
                        return QueryType::FileSearch(potential_name);
                    }
                }
            }
        }

        // 2. DÉTECTION DE QUESTION DE SUIVI EXPLICITE
        // Seulement les références très claires aux documents précédents
        // Les suivis implicites seront détectés par l'analyse d'overlap
        if has_context {
            let has_explicit_ref =
                query_lower.contains("ce document")
                || query_lower.contains("cette source")
                || query_lower.contains("le document mentionné")
                || query_lower.contains("celui-ci")
                || query_lower.contains("celle-ci")
                || query_lower.contains("tu as dit")
                || query_lower.contains("tu as mentionné")
                || query_lower.contains("en savoir plus sur ce")
                || query_lower.contains("plus de détails sur ce");

            if has_explicit_ref {
                println!("🔄 Question de suivi EXPLICITE détectée");
                return QueryType::ExplicitFollowup;
            }
        }

        // 3. NOUVELLE RECHERCHE (l'overlap déterminera si c'est une continuation)
        QueryType::NewSearch
    }

    /// Cherche un fichier spécifique par son nom dans l'index
    fn search_file_by_name(&self, filename_pattern: &str) -> Vec<AssistMeSource> {
        // D'abord chercher dans les sources précédentes
        let matching: Vec<AssistMeSource> = self.last_sources.iter()
            .filter(|s| {
                let name_lower = s.filename.to_lowercase();
                let pattern_lower = filename_pattern.to_lowercase();
                name_lower.contains(&pattern_lower) || pattern_lower.contains(&name_lower)
            })
            .cloned()
            .collect();

        if !matching.is_empty() {
            println!("📁 Fichier trouvé dans sources précédentes: {} match(es)", matching.len());
            return matching;
        }

        // TODO: Chercher dans la DB si pas trouvé dans les sources précédentes
        Vec::new()
    }

    /// Formate les erreurs Groq de manière user-friendly
    fn format_groq_error(error_str: &str) -> String {
        if error_str.contains("429") || error_str.contains("Rate limit") || error_str.contains("Too Many") {
            "⚠️ **Limite de requêtes atteinte**\n\nGroq limite les requêtes gratuites.\nAttendez ~30 secondes et réessayez.".to_string()
        } else if error_str.contains("403") || error_str.contains("Access denied") {
            "⚠️ **Connexion bloquée**\n\nVérifiez votre connexion réseau ou VPN.".to_string()
        } else if error_str.contains("413") || error_str.contains("Payload") {
            "⚠️ **Requête trop longue**\n\nEssayez une question plus courte.".to_string()
        } else {
            format!("⚠️ Erreur de connexion: {}", error_str.chars().take(100).collect::<String>())
        }
    }

    /// Extrait les mots-clés significatifs d'une requête utilisateur
    /// Utilisé pour la recherche Tantivy parallèle (noms de fichiers)
    fn extract_keywords(query: &str) -> Vec<String> {
        // Stop words français + anglais à ignorer
        let stop_words: std::collections::HashSet<&str> = [
            // Français
            "le", "la", "les", "un", "une", "des", "de", "du", "au", "aux",
            "ce", "cette", "ces", "mon", "ma", "mes", "ton", "ta", "tes",
            "son", "sa", "ses", "notre", "nos", "votre", "vos", "leur", "leurs",
            "je", "tu", "il", "elle", "nous", "vous", "ils", "elles", "on",
            "qui", "que", "quoi", "dont", "où", "comment", "pourquoi", "quand",
            "est", "sont", "suis", "es", "sommes", "êtes", "était", "être",
            "as", "avons", "avez", "ont", "avoir", "eu", "été",
            // NOTE: "ai" retiré car c'est aussi un terme technique (AI = Intelligence Artificielle)
            "faire", "fait", "fais", "font", "fera", "ferait",
            "pouvoir", "peut", "peux", "peuvent", "pouvez", "pourrait",
            "vouloir", "veut", "veux", "veulent", "voulez", "voudrait",
            "devoir", "doit", "dois", "doivent", "devez", "devrait",
            "savoir", "sait", "sais", "savent", "savez",
            "aller", "va", "vais", "vont", "allez", "allait",
            "et", "ou", "mais", "donc", "car", "ni", "or",
            "dans", "sur", "sous", "avec", "sans", "pour", "par", "en", "vers",
            "ici", "là", "tout", "tous", "toute", "toutes", "très", "plus", "moins",
            "bien", "mal", "aussi", "encore", "déjà", "jamais", "toujours",
            "oui", "non", "si", "ne", "pas", "rien", "personne", "quelque",
            "autre", "même", "tel", "quel", "quelle", "quels", "quelles",
            "moi", "toi", "lui", "eux", "y", "se", "me", "te",
            // Questions/demandes
            "parle", "parler", "dis", "dire", "raconte", "explique", "expliquer",
            "donne", "donner", "montre", "montrer", "trouve", "trouver",
            "cherche", "chercher", "regarde", "regarder",
            "peux", "pourrais", "voudrais", "aimerais",
            "ça", "cela", "ceci",
            // Anglais courant
            "the", "a", "an", "is", "are", "was", "were", "be", "been", "being",
            "have", "has", "had", "do", "does", "did", "will", "would", "could", "should",
            "can", "may", "might", "must", "shall",
            "i", "you", "he", "she", "it", "we", "they", "me", "him", "her", "us", "them",
            "my", "your", "his", "its", "our", "their",
            "this", "that", "these", "those",
            "what", "which", "who", "whom", "whose", "where", "when", "why", "how",
            "and", "or", "but", "if", "because", "as", "until", "while",
            "of", "at", "by", "for", "with", "about", "against", "between", "into",
            "through", "during", "before", "after", "above", "below", "to", "from",
            "up", "down", "in", "out", "on", "off", "over", "under",
            "again", "further", "then", "once", "here", "there", "all", "each",
            "few", "more", "most", "other", "some", "such", "no", "not", "only",
            "own", "same", "so", "than", "too", "very", "just", "also",
            "know", "tell", "say", "said", "talk", "speak",
            // Termes génériques de recherche
            "document", "documents", "fichier", "fichiers", "file", "files",
            "information", "informations", "info", "infos",
            "sujet", "propos", "concernant", "relatif", "lié",
            "y'a", "til", "ya", "il",
            "referencer", "référencer", "reference", "réference",
        ].iter().cloned().collect();

        // Extraire les mots significatifs
        let words: Vec<String> = query
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
            .filter(|w| {
                let w = w.trim();
                // Garder les mots de 2+ caractères qui ne sont pas des stop words
                w.len() >= 2 && !stop_words.contains(w)
            })
            .map(|s| s.to_string())
            .collect();

        // Générer automatiquement des bigrams (termes composés de 2 mots consécutifs)
        // Exemple: "machine learning algorithm" → ["machine_learning", "learning_algorithm"]
        let mut keywords = words.clone();

        // Créer des bigrams à partir des mots significatifs extraits
        if words.len() >= 2 {
            for window in words.windows(2) {
                let w1 = &window[0];
                let w2 = &window[1];

                // Générer différentes formes du bigram
                keywords.push(format!("{}{}", w1, w2));      // machinelearning
                keywords.push(format!("{}_{}", w1, w2));     // machine_learning
                keywords.push(format!("{}-{}", w1, w2));     // machine-learning
            }
        }

        // Aussi chercher des mots adjacents dans la query originale (pas juste les mots extraits)
        // Pour capturer des patterns comme "edge ai" même si "ai" est court
        let query_lower = query.to_lowercase();
        let query_words: Vec<&str> = query_lower
            .split_whitespace()
            .filter(|w| w.len() >= 2)
            .collect();

        if query_words.len() >= 2 {
            for window in query_words.windows(2) {
                let w1 = window[0].trim_matches(|c: char| !c.is_alphanumeric());
                let w2 = window[1].trim_matches(|c: char| !c.is_alphanumeric());

                // Ne garder que si au moins un des deux n'est pas un stop word
                if !stop_words.contains(w1) || !stop_words.contains(w2) {
                    if w1.len() >= 2 && w2.len() >= 2 {
                        keywords.push(format!("{}{}", w1, w2));
                        keywords.push(format!("{}_{}", w1, w2));
                        keywords.push(format!("{}-{}", w1, w2));
                    }
                }
            }
        }

        // Dédupliquer et trier par longueur (plus longs = plus spécifiques)
        let mut unique: Vec<String> = keywords.into_iter().collect::<std::collections::HashSet<_>>().into_iter().collect();
        unique.sort_by(|a, b| b.len().cmp(&a.len()));

        // Limiter à 5 mots-clés max
        unique.truncate(5);

        println!("🔑 Keywords extracted: {:?}", unique);
        unique
    }

    /// Calcule le pourcentage d'overlap entre les nouvelles sources et les précédentes
    /// Retourne une décision: nouvelle conversation ou continuation
    fn analyze_context_overlap(
        new_sources: &[AssistMeSource],
        previous_sources: &[AssistMeSource],
    ) -> ContextDecision {
        if previous_sources.is_empty() || new_sources.is_empty() {
            println!("🆕 Pas de contexte précédent ou pas de nouvelles sources → Nouveau contexte");
            return ContextDecision::NewContext;
        }

        // Collecter les noms de fichiers uniques (sans extension pour plus de flexibilité)
        use std::collections::HashSet;

        let previous_files: HashSet<String> = previous_sources.iter()
            .map(|s| s.file_path.to_lowercase())
            .collect();

        let new_files: HashSet<String> = new_sources.iter()
            .map(|s| s.file_path.to_lowercase())
            .collect();

        // Compter les fichiers en commun
        let common_count = new_files.intersection(&previous_files).count();
        let total_new = new_files.len();

        let overlap_ratio = if total_new > 0 {
            common_count as f32 / total_new as f32
        } else {
            0.0
        };

        println!("📊 Overlap analysis: {}/{} fichiers en commun ({:.0}%)",
            common_count, total_new, overlap_ratio * 100.0);

        // Seuil: si > 40% des nouveaux résultats sont dans les précédents → continuation
        if overlap_ratio >= 0.4 {
            println!("🔄 Continuation détectée (overlap >= 40%)");
            ContextDecision::ContinueContext
        } else {
            println!("🆕 Nouvelle conversation détectée (overlap < 40%)");
            ContextDecision::NewContext
        }
    }

    /// Charge le contenu des top N fichiers sources avec allocation dynamique
    /// Les sources plus pertinentes reçoivent plus de contexte
    /// Retourne: Vec<(filename, content, score)>
    fn load_full_documents(
        sources: &[AssistMeSource],
        max_docs: usize,
        total_words_budget: usize,
    ) -> Vec<(String, String, f32)> {
        use crate::extractors::extract_text_from_file;
        use std::collections::HashSet;

        // 1. Dédupliquer les sources par fichier (garder le meilleur score)
        let mut unique_sources: Vec<&AssistMeSource> = Vec::new();
        let mut seen_files: HashSet<String> = HashSet::new();

        for source in sources {
            if !seen_files.contains(&source.file_path) {
                seen_files.insert(source.file_path.clone());
                unique_sources.push(source);
                if unique_sources.len() >= max_docs {
                    break;
                }
            }
        }

        // 2. Calculer l'allocation de mots basée sur le score (pondération)
        let total_score: f32 = unique_sources.iter().map(|s| s.score).sum();
        let allocations: Vec<usize> = if total_score > 0.0 {
            unique_sources.iter()
                .map(|s| ((s.score / total_score) * total_words_budget as f32) as usize)
                .map(|w| w.max(200).min(total_words_budget)) // Min 200, max budget
                .collect()
        } else {
            vec![total_words_budget / unique_sources.len().max(1); unique_sources.len()]
        };

        println!("📊 Context allocation: {} docs, {} total words", unique_sources.len(), total_words_budget);

        // 3. Charger le contenu avec allocation dynamique
        let mut result = Vec::new();

        for (source, max_words) in unique_sources.iter().zip(allocations.iter()) {
            match extract_text_from_file(&source.file_path) {
                Ok(content) => {
                    let word_count = content.split_whitespace().count();
                    let words_to_take = (*max_words).min(word_count);

                    let final_content = if word_count > *max_words {
                        let truncated: String = content
                            .split_whitespace()
                            .take(*max_words)
                            .collect::<Vec<_>>()
                            .join(" ");
                        format!("{}\n[... document tronqué ...]", truncated)
                    } else {
                        content
                    };

                    println!("📄 {} → {}/{} words (score: {:.0}%)",
                        source.filename, words_to_take, word_count, source.score * 100.0);

                    result.push((source.filename.clone(), final_content, source.score));
                }
                Err(e) => {
                    eprintln!("⚠️ Could not load {}: {}", source.filename, e);
                    result.push((source.filename.clone(), source.excerpt.clone(), source.score));
                }
            }
        }

        result
    }

    /// Traite les résultats de recherche sémantique
    fn process_search_results(&mut self) {
        if let Some(ref rx) = self.search_results_rx {
            if let Ok(sources) = rx.try_recv() {
                self.assist_me_results = sources.clone();
                self.assist_me_loading = false;
                self.search_results_rx = None; // Fermer le channel

                if self.assist_me_results.is_empty() {
                    // ÉTAPE 1: Si pas encore enrichi et on a Groq → lancer enrichissement
                    if self.assist_me_retry_count == 0 && self.groq_client.is_some() {
                        println!("🤖 0 résultats → Lancement enrichissement Groq...");
                        self.assist_me_error = Some("🔄 Enrichissement de la requête...".to_string());
                        self.assist_me_enriching = true;
                        self.assist_me_loading = true; // Garder le loading
                        self.assist_me_retry_count = 1;

                        // Lancer l'enrichissement en background
                        let query = self.assist_me_query.clone();
                        let groq = self.groq_client.clone().unwrap();
                        let (tx, rx) = unbounded::<Vec<String>>();
                        self.enrichment_rx = Some(rx);

                        std::thread::spawn(move || {
                            match groq.extract_search_keywords(&query) {
                                Ok(keywords) => {
                                    println!("🤖 Groq enrichment success: {:?}", keywords);
                                    let _ = tx.send(keywords);
                                }
                                Err(e) => {
                                    eprintln!("❌ Groq enrichment error: {}", e);
                                    let _ = tx.send(Vec::new());
                                }
                            }
                        });
                        return; // Attendre l'enrichissement
                    }

                    // ÉTAPE 2: Après enrichissement ou si pas de Groq → fallback
                    if self.assist_me_view_mode == AssistMeViewMode::Chat && !self.last_context_docs.is_empty() {
                        println!("🔄 Aucun résultat après enrichissement - réutilisation contexte précédent");
                        self.assist_me_error = Some("ℹ️ Utilisation du contexte précédent".to_string());

                        let context_docs = self.last_context_docs.clone();
                        let display_sources = self.last_sources.clone();

                        let response_text = if let Some(ref groq) = self.groq_client {
                            let history: Vec<(String, String)> = self.chat_messages.iter()
                                .map(|msg| {
                                    let role = match msg.role {
                                        ChatRole::User => "user".to_string(),
                                        ChatRole::Assistant => "assistant".to_string(),
                                    };
                                    (role, msg.content.clone())
                                })
                                .collect();

                            match groq.generate_rag_response_with_history(&self.assist_me_query, &context_docs, &history) {
                                Ok(response) => response,
                                Err(e) => Self::format_groq_error(&e.to_string()),
                            }
                        } else {
                            "Je n'ai pas trouvé de nouveaux documents mais vous pouvez consulter les sources précédentes.".to_string()
                        };

                        let assistant_msg = ChatMessage {
                            role: ChatRole::Assistant,
                            content: response_text,
                            sources: display_sources,
                            timestamp: chrono::Local::now().format("%H:%M").to_string(),
                        };
                        self.chat_messages.push(assistant_msg);
                    } else {
                        self.assist_me_error = Some("❌ Aucun résultat trouvé".to_string());

                        if self.assist_me_view_mode == AssistMeViewMode::Chat {
                            let assistant_msg = ChatMessage {
                                role: ChatRole::Assistant,
                                content: "Je n'ai pas trouvé de documents pertinents pour votre question. Essayez de reformuler ou d'utiliser d'autres mots-clés.".to_string(),
                                sources: Vec::new(),
                                timestamp: chrono::Local::now().format("%H:%M").to_string(),
                            };
                            self.chat_messages.push(assistant_msg);
                        }
                    }

                    // Reset retry count pour la prochaine recherche
                    self.assist_me_retry_count = 0;
                } else {
                    self.assist_me_error = Some(format!("✅ {} sources trouvées", self.assist_me_results.len()));

                    // En mode Chat, générer une réponse avec Groq LLM
                    if self.assist_me_view_mode == AssistMeViewMode::Chat {
                        // =================================================================
                        // LOGIQUE SIMPLIFIÉE - L'utilisateur contrôle via bouton "Nouvelle Conv"
                        // =================================================================
                        // - Par défaut: TOUJOURS continuer (fusionner nouveau + ancien contexte)
                        // - Nouvelle conv: UNIQUEMENT si user clique le bouton
                        // =================================================================

                        let (context_docs, display_sources) = if self.assist_me_force_new_conversation {
                            // 🆕 NOUVELLE CONVERSATION - user a cliqué le bouton
                            println!("🆕 Nouvelle conversation forcée par l'utilisateur");

                            // Reset le flag
                            self.assist_me_force_new_conversation = false;

                            // Clear l'ancien contexte
                            self.last_context_docs.clear();
                            self.last_sources.clear();

                            // Charger les nouveaux documents
                            let new_docs = Self::load_full_documents(&sources, 3, 1800);
                            self.last_context_docs = new_docs.clone();
                            self.last_sources = sources.clone();

                            self.assist_me_error = Some("🆕 Nouvelle conversation démarrée".to_string());
                            (new_docs, sources.clone())

                        } else if self.last_context_docs.is_empty() {
                            // 🚀 PREMIÈRE QUESTION - pas de contexte précédent
                            println!("🚀 Première question - création du contexte initial");

                            let new_docs = Self::load_full_documents(&sources, 3, 1800);
                            self.last_context_docs = new_docs.clone();
                            self.last_sources = sources.clone();

                            (new_docs, sources.clone())

                        } else {
                            // 🔄 CONTINUATION - fusionner nouveau + ancien contexte
                            println!("🔄 Continuation - fusion des contextes");

                            // Charger les nouveaux documents pertinents
                            let new_docs = Self::load_full_documents(&sources, 2, 1200);

                            // Fusionner: nouveaux docs + anciens docs non présents
                            let mut combined_docs = new_docs.clone();
                            for old_doc in &self.last_context_docs {
                                // Ajouter les anciens docs qui ne sont pas dans les nouveaux
                                if !combined_docs.iter().any(|(name, _, _)| name == &old_doc.0) {
                                    combined_docs.push(old_doc.clone());
                                }
                            }

                            // Garder les 4 meilleurs docs (plus de contexte pour questions de suivi)
                            combined_docs.truncate(4);

                            // Combiner les sources pour l'affichage
                            let mut combined_sources = sources.clone();
                            for old_source in &self.last_sources {
                                if !combined_sources.iter().any(|s| s.file_path == old_source.file_path) {
                                    combined_sources.push(old_source.clone());
                                }
                            }
                            combined_sources.truncate(5);

                            println!("📚 Contexte fusionné: {} docs ({} nouveaux + anciens)", combined_docs.len(), new_docs.len());

                            // Mettre à jour le contexte
                            self.last_context_docs = combined_docs.clone();
                            self.last_sources = combined_sources.clone();

                            self.assist_me_error = Some(format!("🔄 {} docs en contexte", combined_docs.len()));
                            (combined_docs, combined_sources)
                        };

                        let response_text = if let Some(ref groq) = self.groq_client {
                            // Construire l'historique de conversation (user/assistant pairs)
                            let history: Vec<(String, String)> = self.chat_messages.iter()
                                .map(|msg| {
                                    let role = match msg.role {
                                        ChatRole::User => "user".to_string(),
                                        ChatRole::Assistant => "assistant".to_string(),
                                    };
                                    (role, msg.content.clone())
                                })
                                .collect();

                            // Appeler Groq avec le contexte ET l'historique
                            match groq.generate_rag_response_with_history(&self.assist_me_query, &context_docs, &history) {
                                Ok(response) => response,
                                Err(e) => {
                                    let error_str = e.to_string();
                                    eprintln!("⚠️ Erreur Groq: {}", error_str);

                                    // Cas spécial 429: message sans sources pour éviter confusion
                                    if error_str.contains("429") || error_str.contains("Rate limit") || error_str.contains("Too Many") {
                                        let rate_limit_msg = ChatMessage {
                                            role: ChatRole::Assistant,
                                            content: Self::format_groq_error(&error_str),
                                            sources: Vec::new(),
                                            timestamp: chrono::Local::now().format("%H:%M").to_string(),
                                        };
                                        self.chat_messages.push(rate_limit_msg);
                                        return;
                                    }

                                    // Autres erreurs: utiliser le formateur
                                    Self::format_groq_error(&error_str)
                                }
                            }
                        } else {
                            format!("J'ai trouvé {} document(s) qui pourraient répondre à votre question.", display_sources.len())
                        };

                        let assistant_msg = ChatMessage {
                            role: ChatRole::Assistant,
                            content: response_text,
                            sources: display_sources,
                            timestamp: chrono::Local::now().format("%H:%M").to_string(),
                        };
                        self.chat_messages.push(assistant_msg);
                    }
                }

                println!("✅ Search results received: {} sources", self.assist_me_results.len());
            }
        }
    }

    /// Traite les résultats d'enrichissement Groq et relance la recherche
    fn process_enrichment_results(&mut self) {
        if let Some(ref rx) = self.enrichment_rx {
            if let Ok(keywords) = rx.try_recv() {
                println!("🤖 Enrichment received: {:?}", keywords);
                self.enrichment_rx = None;
                self.assist_me_enriching = false;

                if keywords.is_empty() {
                    // Pas de keywords → fallback
                    println!("⚠️ No keywords from Groq, falling back");
                    self.assist_me_loading = false;
                    self.assist_me_error = Some("❌ Aucun résultat trouvé".to_string());

                    if self.assist_me_view_mode == AssistMeViewMode::Chat {
                        let assistant_msg = ChatMessage {
                            role: ChatRole::Assistant,
                            content: "Je n'ai pas trouvé de documents pertinents pour votre question.".to_string(),
                            sources: Vec::new(),
                            timestamp: chrono::Local::now().format("%H:%M").to_string(),
                        };
                        self.chat_messages.push(assistant_msg);
                    }
                    self.assist_me_retry_count = 0;
                    return;
                }

                // Relancer la recherche avec les keywords enrichis
                println!("🔄 Re-searching with enriched keywords: {:?}", keywords);
                self.assist_me_error = Some(format!("🔄 Recherche: {}...", keywords.join(", ")));

                // Créer une nouvelle query combinant les keywords
                let enriched_query = keywords.join(" ");

                // Lancer une nouvelle recherche sémantique avec les keywords
                if let Some(ref vector_engine) = self.vector_engine {
                    let vector_engine = vector_engine.clone();
                    let database = self.database.clone();
                    let top_k = self.model_top_k;
                    let ef_search = self.model_ef_search;
                    let min_score = self.model_min_score;
                    let fuzzy_enabled = self.assist_me_fuzzy_enabled;

                    let (tx, rx) = unbounded::<Vec<AssistMeSource>>();
                    self.search_results_rx = Some(rx);

                    std::thread::spawn(move || {
                        println!("🔍 Enriched search for: '{}' (top_k={})", enriched_query, top_k);

                        match vector_engine.lock().unwrap().search(&enriched_query, top_k, ef_search, min_score, fuzzy_enabled) {
                            Ok(results) => {
                                println!("✅ Enriched search found {} results", results.len());

                                let mut sources = Vec::new();
                                for result in results {
                                    let (file_path, filename) = match database.as_ref().and_then(|db| {
                                        db.with_conn(|conn| crate::database::queries::get_path_by_file_id(conn, result.file_id)).ok().flatten()
                                    }) {
                                        Some(path) => {
                                            let filename = std::path::Path::new(&path)
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or("Unknown")
                                                .to_string();
                                            (path, filename)
                                        }
                                        None => (format!("file_{}.txt", result.file_id), format!("Document_{}", result.file_id))
                                    };

                                    let excerpt = match database.as_ref().and_then(|db| {
                                        db.with_conn(|conn| crate::database::queries::get_chunk_by_id(conn, result.chunk_id)).ok().flatten()
                                    }) {
                                        Some(chunk) => {
                                            let text = &chunk.text;
                                            if text.chars().count() > 200 {
                                                format!("{}...", text.chars().take(200).collect::<String>())
                                            } else {
                                                text.clone()
                                            }
                                        }
                                        None => result.text.clone()
                                    };

                                    sources.push(AssistMeSource {
                                        file_path,
                                        filename,
                                        excerpt,
                                        score: result.score,
                                        chunk_index: (result.chunk_id % 1_000_000) as usize,
                                    });
                                }

                                let _ = tx.send(sources);
                            }
                            Err(e) => {
                                eprintln!("❌ Enriched search error: {}", e);
                                let _ = tx.send(Vec::new());
                            }
                        }
                    });
                }
            }
        }
    }
}

impl eframe::App for XFinderApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // Lazy initialization au premier frame (DB, Tray, Hotkey)
        // L'UI est déjà affichée, donc pas de freeze au démarrage
        self.lazy_init();

        // Gérer la fermeture de fenêtre (hide to tray)
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.config.ui.minimize_to_tray && self.system_tray.is_some() {
                // Cacher complètement de la barre des tâches (hide to tray)
                hide_from_taskbar();
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            // Sinon, laisser l'application se fermer normalement
        }

        // Traiter les événements du system tray
        self.process_tray_events(ctx, frame);

        // Traiter le hotkey global Ctrl+Shift+F
        if let Some(ref hotkey) = self.hotkey_manager {
            if hotkey.is_triggered() {
                // Restaurer la fenêtre depuis le tray
                crate::system::show_in_taskbar();
                crate::system::restore_window();
                ctx.request_repaint();
            }
        }

        // Traiter les événements watchdog à chaque frame (low latency)
        self.process_watchdog_events();

        // Traiter la progression de l'indexation
        self.process_indexing_progress();

        // Traiter les statistiques d'indexation sémantique
        self.process_semantic_indexing_stats();

        // Traiter les résultats de recherche sémantique
        self.process_search_results();

        // Traiter les résultats d'enrichissement Groq
        self.process_enrichment_results();

        render_top_panel(ctx, self);
        render_side_panel(ctx, self);

        // Router selon le mode actuel
        match self.current_mode {
            AppMode::ClassicSearch => {
                render_main_ui(ctx, self);
            }
            AppMode::AssistMe => {
                render_assist_me_ui(ctx, self);
            }
        }

        render_preview_panel(ctx, self);
        render_settings_modal(ctx, self);
        render_statistics_modal(ctx, self);

        // Redemander un repaint pour traiter les événements en continu
        if self.watchdog_enabled || self.indexing_in_progress || self.vector_indexing_in_progress.load(Ordering::Relaxed) {
            ctx.request_repaint();
        } else if self.system_tray.is_some() || self.hotkey_manager.is_some() {
            // Pour le tray et hotkey, utiliser un délai de 200ms pour économiser les ressources
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}
