// src/app/mod.rs
// Module principal de l'application - coordonnation

// Exporter les types et structures
mod types;
mod state;

pub use types::*;
pub use state::*;

// Modules de fonctionnalités (à créer progressivement)
// mod indexing;
// mod vector;
// mod search;
// mod assist_me;
// mod lifecycle;

// Réexporter les implémentations de méthodes
// qui sont encore dans le fichier d'origine
mod methods;
pub use methods::*;
