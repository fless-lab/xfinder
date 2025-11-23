// src/app/mod.rs
// Module principal de l'application - coordination

// Exporter les types et structures
mod types;
mod state;

pub use types::*;
pub use state::*;

// NOTE: Pour l'instant toutes les méthodes sont dans methods.rs
// Les modules ci-dessous seront activés progressivement après refactoring
// mod indexing;    // Indexation classique Tantivy
// mod vector;      // Indexation sémantique
// mod search;      // Recherche classique
// mod assist_me;   // Mode Assist Me (IA)
// mod lifecycle;   // Événements & eframe::App

// Méthodes (tout est ici pour l'instant)
mod methods;
pub use methods::*;
