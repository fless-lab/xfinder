// src/app/mod.rs
// Module principal de l'application - coordination

// Exporter les types et structures
mod types;
mod state;

pub use types::*;
pub use state::*;

// Modules de fonctionnalités
mod indexing;    // ✅ Indexation classique Tantivy
mod vector;      // Indexation sémantique
mod search;      // Recherche classique  
mod assist_me;   // Mode Assist Me (IA)
mod lifecycle;   // Événements & eframe::App

// Méthodes temporaires encore dans methods.rs
mod methods;
pub use methods::*;
