// src/app/types.rs
// Types, enums et structures de données pour XFinder

use chrono::NaiveDate;

// ============================================================================
// Indexation
// ============================================================================

/// Message de progression de l'indexation
#[derive(Debug, Clone)]
pub struct IndexProgress {
    pub indexed_count: usize,
    pub total_files: usize,
    pub current_path: String,
}

/// Statut de l'index
#[derive(Default)]
pub struct IndexStatus {
    pub is_ready: bool,
    pub file_count: usize,
    pub last_update: Option<String>,
    pub indexed_path: Option<String>,
    pub current_indexed: usize,
    pub total_to_index: usize,
}

// ============================================================================
// Filtres et Tri
// ============================================================================

/// Type de fichier pour filtrage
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

/// Ordre de tri des résultats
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

// ============================================================================
// UI State
// ============================================================================

/// Onglets de la fenêtre de paramètres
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

// ============================================================================
// Modes
// ============================================================================

/// Mode de l'application (Recherche classique vs Assist Me)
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

// ============================================================================
// Assist Me
// ============================================================================

/// Source trouvée par Assist Me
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

/// Mode d'affichage dans Assist Me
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

/// Message dans le chat Assist Me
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
