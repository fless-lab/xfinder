// src/ui/side_panel.rs
// Panneau latéral avec statut de l'index

use eframe::egui;
use crate::app::{XFinderApp, AppMode, AssistMeViewMode};

pub fn render_side_panel(ctx: &egui::Context, app: &mut XFinderApp) {
    egui::SidePanel::left("side_panel")
        .min_width(280.0)
        .show(ctx, |ui| {
            // Rendre tout le contenu scrollable verticalement
            egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(10.0);

            // Router selon le mode
            match app.current_mode {
                AppMode::ClassicSearch => render_classic_sidebar(ui, app),
                AppMode::AssistMe => render_assist_me_sidebar(ui, app),
            }
            });
        });
}

fn render_classic_sidebar(ui: &mut egui::Ui, app: &mut XFinderApp) {
    ui.heading("Statut de l'Index");
    ui.add_space(10.0);

    ui.separator();

            ui.label(format!(
                "Etat: {}",
                if app.index_status.is_ready {
                    "Pret"
                } else {
                    "Non charge"
                }
            ));

            ui.label(format!("Emplacement: {}", app.index_dir.display()));

            ui.label(format!(
                "Fichiers indexes: {}",
                app.index_status.file_count
            ));

            // Afficher la progression pendant l'indexation
            if app.indexing_in_progress {
                ui.add_space(5.0);
                ui.label(format!(
                    "Indexation: {}/{} fichiers",
                    app.index_status.current_indexed,
                    app.index_status.total_to_index
                ));

                // Progress bar (couleur cohérente avec l'UI)
                if app.index_status.total_to_index > 0 {
                    let progress = app.index_status.current_indexed as f32 /
                                  app.index_status.total_to_index as f32;
                    let mut pb = egui::ProgressBar::new(progress)
                        .show_percentage()
                        .animate(true);

                    // Couleur grise/orange comme le reste
                    pb = pb.fill(egui::Color32::from_rgb(200, 150, 100));
                    ui.add(pb);
                }
            }

            if let Some(ref last_update) = app.index_status.last_update {
                ui.label(format!("Derniere MAJ: {}", last_update));
            } else {
                ui.label("Derniere MAJ: Jamais");
            }

            if let Some(ref indexed_path) = app.index_status.indexed_path {
                ui.label("Chemin indexe:");
                ui.label(indexed_path).on_hover_text(indexed_path);
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            // Option "Scan tout le PC"
            if ui.checkbox(&mut app.scan_entire_pc, "Scan tout le PC (tous les lecteurs)").clicked() {
                if app.scan_entire_pc {
                    app.enable_scan_entire_pc();
                } else {
                    app.disable_scan_entire_pc();
                }
            }

            ui.add_space(5.0);
            ui.separator();
            ui.add_space(5.0);

            ui.label("Dossiers a indexer:");

            // Afficher la liste des dossiers
            let mut to_remove = None;
            for (idx, path) in app.scan_paths.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(format!("{}. {}", idx + 1, path));
                    if !app.scan_entire_pc && ui.button("X").clicked() {
                        to_remove = Some(idx);
                    }
                });
            }

            if let Some(idx) = to_remove {
                app.remove_scan_path(idx);
            }

            ui.add_space(5.0);

            // Désactiver les contrôles si "Scan tout le PC" est activé
            ui.add_enabled_ui(!app.scan_entire_pc, |ui| {
                // Ajouter un nouveau dossier
                if ui.button("+ Ajouter dossier").clicked() {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        app.add_scan_path(path.to_string_lossy().to_string());
                    }
                }

                ui.add_space(5.0);

                // Boutons rapides pour ajouter des dossiers communs
                ui.label("Raccourcis:");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("C:\\").clicked() {
                        app.add_scan_path("C:\\".to_string());
                    }
                    if ui.button("D:\\").clicked() {
                        app.add_scan_path("D:\\".to_string());
                    }
                    if ui.button("Downloads").clicked() {
                        if let Some(downloads) = dirs::download_dir() {
                            app.add_scan_path(downloads.to_string_lossy().to_string());
                        }
                    }
                    if ui.button("Documents").clicked() {
                        if let Some(docs) = dirs::document_dir() {
                            app.add_scan_path(docs.to_string_lossy().to_string());
                        }
                    }
                    if ui.button("Bureau").clicked() {
                        if let Some(desktop) = dirs::desktop_dir() {
                            app.add_scan_path(desktop.to_string_lossy().to_string());
                        }
                    }
                });
            });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            // Configuration de la limite
            ui.label("Limite de fichiers:");

            if ui.checkbox(&mut app.no_file_limit, "Pas de limite (indexer tous les fichiers)").clicked() {
                // Si on active "Pas de limite", on n'a plus besoin du slider
            }

            // Désactiver le slider si "Pas de limite" est activé
            ui.add_enabled_ui(!app.no_file_limit, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut app.max_files_to_index, 1000..=5000000)
                        .logarithmic(true)
                        .text("fichiers"));
                });
                ui.label(format!("(Max: {} fichiers)", app.max_files_to_index));
            });

            if app.no_file_limit {
                ui.label("(Mode: Aucune limite)");
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            // Configuration des n-grams: [Box] O-------O [Box]
            ui.horizontal(|ui| {
                // Box Min
                ui.add(egui::DragValue::new(&mut app.min_ngram_size)
                    .speed(1)
                    .clamp_range(1..=app.max_ngram_size));

                // Slider Min (range complet pour alignement visuel)
                ui.add(egui::Slider::new(&mut app.min_ngram_size, 1..=255)
                    .show_value(false));

                // Slider Max (range complet pour alignement visuel)
                ui.add(egui::Slider::new(&mut app.max_ngram_size, 1..=255)
                    .show_value(false));

                // Box Max
                ui.add(egui::DragValue::new(&mut app.max_ngram_size)
                    .speed(1)
                    .clamp_range(app.min_ngram_size..=255));
            });
            ui.small(format!("Range: {}-{} chars", app.min_ngram_size, app.max_ngram_size));
            ui.small("Fragments recherche | 2-20: rapide | 2-100: lent+flexible");
            ui.colored_label(egui::Color32::from_rgb(255, 150, 50), "⚠ Réindexer pour appliquer");

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            ui.label("Actions:");

            // Détection de changement de chemin
            let path_changed = app.is_path_changed();
            if path_changed && app.index_status.indexed_path.is_some() {
                ui.colored_label(
                    egui::Color32::from_rgb(255, 165, 0),
                    "ATTENTION: Chemin different de l'index actuel!"
                );
                ui.add_space(5.0);
            }

            ui.horizontal(|ui| {
                if ui.button("Nouvelle Indexation").clicked() {
                    app.start_indexing(true); // Efface l'ancien
                }

                if ui.button("Rafraichir").clicked() {
                    app.refresh_index(); // Ajoute par-dessus
                }

                // Bouton Pause/Resume (seulement si indexation en cours)
                if app.indexing_in_progress {
                    if app.is_indexing_paused() {
                        if ui.button("▶ Reprendre").clicked() {
                            app.resume_indexing();
                        }
                    } else {
                        if ui.button("⏸ Pause").clicked() {
                            app.pause_indexing();
                        }
                    }
                }
            });

            ui.add_space(5.0);

            if ui.button("Charger Index Existant").clicked() {
                app.load_index();
            }

            // Aide contextuelle
            ui.add_space(5.0);
            ui.separator();
            ui.add_space(5.0);
            ui.label("Info:");
            ui.label("- Nouvelle: Efface l'ancien index");
            ui.label("- Rafraichir: Ajoute nouveaux fichiers");

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            // Watchdog
            ui.label("Surveillance en temps reel:");
            ui.horizontal(|ui| {
                if app.watchdog_enabled {
                    ui.label(format!("ACTIF ({} mises a jour)", app.watchdog_update_count));
                    if ui.button("Desactiver").clicked() {
                        app.disable_watchdog();
                    }
                } else {
                    ui.label("INACTIF");
                    if ui.button("Activer").clicked() {
                        app.enable_watchdog();
                    }
                }
            });

            if app.watchdog_enabled {
                ui.label("Detection auto: ajout/modification/suppression");
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            // Bouton paramètres
            if ui.button("⚙️ Paramètres").clicked() {
                app.show_settings_modal = true;
            }

            // Padding en bas pour éviter que le contenu soit collé au bord
            ui.add_space(20.0);
}

fn render_assist_me_sidebar(ui: &mut egui::Ui, app: &mut XFinderApp) {
    ui.heading("Assist Me 🤖");
    ui.add_space(10.0);

    // Toggle Chat / Geek mode
    ui.horizontal(|ui| {
        ui.label("Mode:");
        ui.selectable_value(&mut app.assist_me_view_mode, AssistMeViewMode::Chat, "💬 Chat");
        ui.selectable_value(&mut app.assist_me_view_mode, AssistMeViewMode::Geek, "🔧 Geek");
    });

    ui.add_space(5.0);
    ui.separator();

    // Statut sémantique
    ui.label(format!(
        "Etat: {}",
        if app.is_vector_initialized() {
            "Initialisé"
        } else {
            "Non initialisé"
        }
    ));

    if app.is_vector_initialized() {
        let count = app.vector_indexed_count.load(std::sync::atomic::Ordering::Relaxed);
        let chunks = app.vector_total_chunks.load(std::sync::atomic::Ordering::Relaxed);
        ui.label(format!("Fichiers indexés: {}", count));
        ui.label(format!("Chunks créés: {}", chunks));



        // Progress bar si indexation en cours
        if app.vector_indexing_in_progress.load(std::sync::atomic::Ordering::Relaxed) {
            ui.add_space(5.0);
            ui.label("Indexation en cours...");

            ui.horizontal(|ui| {
                ui.spinner();
                let count = app.vector_indexed_count.load(std::sync::atomic::Ordering::Relaxed);
                ui.label(format!("{} fichiers", count));
            });
        }
    }

    ui.add_space(10.0);
    ui.separator();
    ui.add_space(10.0);

    // Actions
    ui.label("Actions:");

    if !app.is_vector_initialized() {
        if ui.button("🚀 Initialiser Assist Me").clicked() {
            app.init_vector_search();
        }
        ui.small("Charge le modèle d'embeddings (all-MiniLM-L6-v2)");
    } else {
        ui.horizontal(|ui| {
            if ui.button("📚 Indexer maintenant").clicked() {
                app.start_vector_indexing();
            }

            if app.vector_indexing_in_progress.load(std::sync::atomic::Ordering::Relaxed) {
                ui.label("En cours...");
            }
        });

        ui.add_space(5.0);

        // Auto-index toggle
        ui.checkbox(&mut app.config.assist_me.auto_index_new_files, "Auto-indexer nouveaux fichiers")
            .on_hover_text("Indexer automatiquement les nouveaux fichiers détectés par le watchdog");

        if app.config.assist_me.auto_index_new_files && !app.watchdog_enabled {
            ui.colored_label(
                egui::Color32::from_rgb(255, 165, 0),
                "⚠️ Watchdog désactivé - activer pour auto-index"
            );
        }

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(10.0);

        // Fuzzy matching (typo tolerance)
        ui.label("Options de recherche:");
        ui.checkbox(&mut app.assist_me_fuzzy_enabled, "🔤 Tolérance aux fautes")
            .on_hover_text("Active la correction automatique des fautes de frappe (Levenshtein distance ≤ 1)");

        if app.assist_me_fuzzy_enabled {
            ui.small("Ex: \"big dta\" → trouve \"big data\"");
        }
    }

    ui.add_space(10.0);
    ui.separator();
    ui.add_space(10.0);

    // Watchdog partagé
    ui.label("Surveillance en temps réel:");
    ui.horizontal(|ui| {
        if app.watchdog_enabled {
            ui.label(format!("ACTIF ({} mises à jour)", app.watchdog_update_count));
            if ui.button("Désactiver").clicked() {
                app.disable_watchdog();
            }
        } else {
            ui.label("INACTIF");
            if ui.button("Activer").clicked() {
                app.enable_watchdog();
            }
        }
    });

    if app.watchdog_enabled {
        ui.label("Détection auto: ajout/modification/suppression");

        if app.config.assist_me.auto_index_new_files {
            ui.colored_label(
                egui::Color32::from_rgb(40, 167, 69),
                "✓ Auto-indexation sémantique activée"
            );
        }
    }

    ui.add_space(10.0);
    ui.separator();
    ui.add_space(10.0);

    // Bouton paramètres
    if ui.button("⚙️ Paramètres").clicked() {
        app.show_settings_modal = true;
    }

    // Padding en bas
    ui.add_space(20.0);
}
