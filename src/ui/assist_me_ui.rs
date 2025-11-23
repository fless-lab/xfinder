// src/ui/assist_me_ui.rs
// Interface du mode Assist Me (recherche sémantique IA)

use eframe::egui;
use crate::app::{XFinderApp, AssistMeViewMode, ChatMessage, ChatRole};

pub fn render_assist_me_ui(ctx: &egui::Context, app: &mut XFinderApp) {
    // Router selon le mode d'affichage
    match app.assist_me_view_mode {
        AssistMeViewMode::Chat => render_chat_mode(ctx, app),
        AssistMeViewMode::Geek => render_geek_mode(ctx, app),
    }
}

// ============================================================================
// MODE CHAT (Conversationnel avec LLM)
// ============================================================================

fn render_chat_mode(ctx: &egui::Context, app: &mut XFinderApp) {
    // Gérer le fichier à analyser depuis Recherche Classique
    // On a le chemin COMPLET → pas besoin de rechercher, on charge directement le contenu !
    if let Some(file_path) = app.file_to_analyze.take() {
        let filename = std::path::Path::new(&file_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&file_path)
            .to_string();

        // Ajouter un message utilisateur
        let user_msg = ChatMessage {
            role: ChatRole::User,
            content: format!("Analyse ce fichier: {}", filename),
            sources: Vec::new(),
            timestamp: chrono::Local::now().format("%H:%M").to_string(),
        };
        app.chat_messages.push(user_msg);

        // ANALYSE DIRECTE: On a le chemin complet, pas besoin de chercher !
        // Charger le contenu du fichier directement
        let content = match crate::extractors::extract_text_from_file(&file_path) {
            Ok(text) => {
                // Limiter à ~2000 mots pour Groq
                let word_count = text.split_whitespace().count();
                if word_count > 2000 {
                    let truncated: String = text
                        .split_whitespace()
                        .take(2000)
                        .collect::<Vec<_>>()
                        .join(" ");
                    format!("{}\n[... document tronqué à 2000 mots ...]", truncated)
                } else {
                    text
                }
            }
            Err(e) => {
                format!("Erreur lecture fichier: {}", e)
            }
        };

        // Créer la source unique (le fichier analysé)
        let source = crate::app::AssistMeSource {
            file_path: file_path.clone(),
            filename: filename.clone(),
            excerpt: if content.len() > 200 {
                format!("{}...", content.chars().take(200).collect::<String>())
            } else {
                content.clone()
            },
            score: 1.0, // 100% - c'est LE fichier demandé
            chunk_index: 0,
        };

        // Mettre à jour le contexte avec ce fichier uniquement
        app.last_context_docs = vec![(filename.clone(), content.clone(), 1.0)];
        app.last_sources = vec![source.clone()];
        app.assist_me_results = vec![source.clone()];

        // Générer la réponse avec Groq
        let response_text = if let Some(ref groq) = app.groq_client {
            let context_docs = vec![(filename.clone(), content, 1.0_f32)];
            match groq.generate_rag_response_with_history(
                &format!("Analyse et résume ce fichier: {}", filename),
                &context_docs,
                &[], // Pas d'historique pour première question
            ) {
                Ok(response) => response,
                Err(e) => format!("⚠️ Erreur Groq: {}", e),
            }
        } else {
            "⚠️ Client Groq non configuré. Configurez votre clé API dans config/groq.toml".to_string()
        };

        // Ajouter la réponse de l'assistant
        let assistant_msg = ChatMessage {
            role: ChatRole::Assistant,
            content: response_text,
            sources: vec![source],
            timestamp: chrono::Local::now().format("%H:%M").to_string(),
        };
        app.chat_messages.push(assistant_msg);
        app.assist_me_error = Some(format!("✅ Fichier analysé: {}", filename));
    }

    egui::CentralPanel::default().show(ctx, |ui| {
        // Header avec bouton "Nouvelle Conversation"
        ui.horizontal(|ui| {
            ui.add_space(10.0);

            // Bouton "Nouvelle Conversation" - toujours visible sauf si messages vides
            if !app.chat_messages.is_empty() {
                if ui.button("🔄 Nouvelle Conversation").clicked() {
                    // Clear tout le contexte
                    app.chat_messages.clear();
                    app.chat_input.clear();
                    app.assist_me_force_new_conversation = true;
                    app.assist_me_results.clear();
                    app.assist_me_error = None;
                    // NOTE: last_context_docs et last_sources seront clear au prochain appel
                    // quand assist_me_force_new_conversation = true
                }

                ui.separator();

                // Indicateur de contexte actif
                if !app.last_context_docs.is_empty() {
                    ui.label(
                        egui::RichText::new(format!("📚 {} doc(s) en contexte", app.last_context_docs.len()))
                            .small()
                            .color(egui::Color32::from_rgb(100, 180, 255))
                    );
                }
            }
        });

        if !app.chat_messages.is_empty() {
            ui.separator();
        }

        // Zone des messages (scrollable)
        let available_height = ui.available_height() - 80.0; // Réserver espace pour l'input

        egui::ScrollArea::vertical()
            .max_height(available_height)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.add_space(20.0);

                if app.chat_messages.is_empty() {
                    // État vide : message de bienvenue
                    render_chat_welcome(ui, app);
                } else {
                    // Afficher les messages
                    for message in &app.chat_messages {
                        render_chat_message(ui, message);
                        ui.add_space(15.0);
                    }
                }

                // Indicateur de chargement
                if app.assist_me_loading {
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        ui.spinner();
                        ui.label("🔍 Recherche en cours...");
                    });
                }

                ui.add_space(20.0);
            });

        ui.separator();

        // Zone d'input en bas (style chat)
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);

            let response = ui.add_sized(
                [ui.available_width() - 100.0, 40.0],
                egui::TextEdit::singleline(&mut app.chat_input)
                    .hint_text("💬 Posez votre question...")
                    .font(egui::FontId::proportional(15.0))
            );

            let send_clicked = ui.button("📤 Envoyer").clicked();
            let enter_pressed = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

            if (send_clicked || enter_pressed) && !app.chat_input.trim().is_empty() {
                // Ajouter le message utilisateur
                let user_msg = ChatMessage {
                    role: ChatRole::User,
                    content: app.chat_input.clone(),
                    sources: Vec::new(),
                    timestamp: chrono::Local::now().format("%H:%M").to_string(),
                };
                app.chat_messages.push(user_msg);

                // Lancer la recherche
                app.assist_me_query = app.chat_input.clone();
                app.perform_vector_search();

                // Clear input
                app.chat_input.clear();
            }
        });
        ui.add_space(10.0);
    });
}

fn render_chat_welcome(ui: &mut egui::Ui, app: &mut XFinderApp) {
    ui.vertical_centered(|ui| {
        ui.add_space(60.0);
        ui.heading("🤖 Bienvenue dans Assist Me");
        ui.add_space(10.0);
        ui.label("Je peux vous aider à trouver des informations dans vos documents.");
        ui.add_space(30.0);

        ui.label("💡 Essayez par exemple :");
        ui.add_space(15.0);

        let suggestions = vec![
            "Qu'est-ce que le Big Data ?",
            "Trouve mes factures récentes",
            "Résumé du projet X",
        ];

        for suggestion in suggestions {
            if ui.button(format!("  {}  ", suggestion)).clicked() {
                app.chat_input = suggestion.to_string();
            }
            ui.add_space(5.0);
        }

        // Info indexation si nécessaire
        if !app.is_vector_initialized() {
            ui.add_space(30.0);
            ui.colored_label(
                egui::Color32::from_rgb(255, 165, 0),
                "⚠️ Veuillez d'abord initialiser et indexer vos documents dans la barre latérale"
            );
        }
    });
}

fn render_chat_message(ui: &mut egui::Ui, message: &ChatMessage) {
    let is_user = message.role == ChatRole::User;
    // Limiter la largeur en fonction de l'écran disponible
    let available = ui.available_width();
    let max_width = (available * 0.75).min(700.0).max(300.0);

    // Conteneur vertical pour éviter les débordements horizontaux
    ui.vertical(|ui| {
        // Alignement : droite pour user, gauche pour assistant
        let layout = if is_user {
            egui::Layout::right_to_left(egui::Align::TOP)
        } else {
            egui::Layout::left_to_right(egui::Align::TOP)
        };

        ui.with_layout(layout, |ui| {
            if !is_user {
                ui.add_space(10.0);
            }

            egui::Frame::none()
                .fill(if is_user {
                    egui::Color32::from_rgb(0, 122, 255) // Bleu pour user
                } else {
                    egui::Color32::from_rgb(50, 50, 55) // Gris foncé pour assistant
                })
                .inner_margin(egui::Margin::same(14.0))
                .rounding(egui::Rounding::same(12.0))
                .show(ui, |ui| {
                    ui.set_max_width(max_width);

                    // Contenu du message avec wrapping explicite
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&message.content)
                                .color(if is_user { egui::Color32::WHITE } else { egui::Color32::from_rgb(230, 230, 230) })
                        ).wrap(true)
                    );

                    // Sources (si assistant et sources disponibles)
                    if !is_user && !message.sources.is_empty() {
                        ui.add_space(12.0);

                        // Dédupliquer les sources par fichier (garder le meilleur score)
                        let unique_sources = deduplicate_sources(&message.sources);

                        // Collapsible sources section
                        egui::CollapsingHeader::new(
                            egui::RichText::new(format!("📎 {} source(s)", unique_sources.len()))
                                .small()
                                .color(egui::Color32::from_rgb(150, 150, 150))
                        )
                        .default_open(true)
                        .show(ui, |ui| {
                            for (idx, source) in unique_sources.iter().enumerate() {
                                render_source_item(ui, idx + 1, source);
                            }
                        });
                    }

                    // Timestamp en bas à droite
                    ui.add_space(5.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        ui.label(
                            egui::RichText::new(&message.timestamp)
                                .small()
                                .color(egui::Color32::from_rgb(100, 100, 100))
                        );
                    });
                });

            if is_user {
                ui.add_space(10.0);
            }
        });
    });
}

/// Déduplique les sources par fichier (garde le meilleur score par fichier)
fn deduplicate_sources(sources: &[crate::app::AssistMeSource]) -> Vec<crate::app::AssistMeSource> {
    use std::collections::HashMap;

    let mut best_by_file: HashMap<String, crate::app::AssistMeSource> = HashMap::new();

    for source in sources {
        let key = source.file_path.clone();
        if let Some(existing) = best_by_file.get(&key) {
            // Garder celui avec le meilleur score
            if source.score > existing.score {
                best_by_file.insert(key, source.clone());
            }
        } else {
            best_by_file.insert(key, source.clone());
        }
    }

    // Convertir en Vec et trier par score décroissant
    let mut result: Vec<_> = best_by_file.into_values().collect();
    result.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    result
}

/// Affiche une source avec menu contextuel
fn render_source_item(ui: &mut egui::Ui, index: usize, source: &crate::app::AssistMeSource) {
    ui.horizontal(|ui| {
        // Badge numéro
        ui.label(
            egui::RichText::new(format!("[{}]", index))
                .small()
                .color(egui::Color32::from_rgb(100, 180, 255))
        );

        // Nom du fichier (cliquable avec curseur main)
        let response = ui.add(
            egui::Button::new(
                egui::RichText::new(&source.filename)
                    .small()
                    .color(egui::Color32::from_rgb(100, 180, 255))
                    .underline()
            )
            .frame(false) // Pas de bordure de bouton
        );

        // Score
        ui.label(
            egui::RichText::new(format!("{:.0}%", source.score * 100.0))
                .small()
                .color(egui::Color32::from_rgb(100, 100, 100))
        );

        // Menu contextuel au clic
        response.context_menu(|ui| {
            ui.set_min_width(200.0);

            ui.label(egui::RichText::new("📄 Détails du fichier").strong());
            ui.separator();

            ui.horizontal(|ui| {
                ui.label("Nom:");
                ui.label(&source.filename);
            });

            ui.horizontal(|ui| {
                ui.label("Score:");
                ui.label(format!("{:.1}%", source.score * 100.0));
            });

            ui.horizontal(|ui| {
                ui.label("Chemin:");
            });
            ui.label(
                egui::RichText::new(&source.file_path)
                    .small()
                    .color(egui::Color32::from_rgb(150, 150, 150))
            );

            ui.separator();

            if ui.button("📂 Ouvrir le fichier").clicked() {
                let _ = opener::open(&source.file_path);
                ui.close_menu();
            }

            if ui.button("📁 Ouvrir le dossier").clicked() {
                if let Some(parent) = std::path::Path::new(&source.file_path).parent() {
                    let _ = opener::open(parent);
                }
                ui.close_menu();
            }

            if ui.button("📋 Copier le chemin").clicked() {
                ui.ctx().copy_text(source.file_path.clone());
                ui.close_menu();
            }
        });

        // Clic simple pour ouvrir directement
        if response.clicked() {
            let _ = opener::open(&source.file_path);
        }
    });
}

// ============================================================================
// MODE GEEK (Affichage technique avec scores)
// ============================================================================

fn render_geek_mode(ctx: &egui::Context, app: &mut XFinderApp) {
    egui::CentralPanel::default().show(ctx, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(40.0);
            ui.heading("🔧 Geek Mode - Chunks & Scores");
            ui.add_space(20.0);

            // Input question
            ui.horizontal(|ui| {
                let response = ui.add_sized(
                    [ui.available_width() - 120.0, 40.0],
                    egui::TextEdit::singleline(&mut app.assist_me_query)
                        .hint_text("💬 Posez votre question en langage naturel...")
                        .font(egui::FontId::proportional(16.0))
                );

                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    app.perform_vector_search();
                }

                if ui.button("🔍 Rechercher").clicked() {
                    app.perform_vector_search();
                }
            });

            ui.add_space(20.0);
        });

        ui.separator();

        // Affichage des messages d'erreur/info pour Assist Me
        if let Some(ref error_msg) = app.assist_me_error {
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                if error_msg.starts_with("✅") {
                    ui.colored_label(egui::Color32::from_rgb(40, 167, 69), error_msg);
                } else if error_msg.starts_with("🚀") {
                    ui.colored_label(egui::Color32::from_rgb(0, 123, 255), error_msg);
                } else {
                    ui.colored_label(egui::Color32::from_rgb(220, 53, 69), error_msg);
                }
            });
            ui.add_space(10.0);
        }

        // Affichage des résultats ou suggestions
        if app.assist_me_loading {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.spinner();
                ui.label("🔍 Recherche sémantique en cours...");
                ui.label("Analyse des documents et calcul de pertinence...");
            });
        } else if !app.assist_me_results.is_empty() {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(10.0);
                ui.label(format!("📚 {} sources pertinentes trouvées", app.assist_me_results.len()));
                ui.add_space(10.0);

                for (idx, source) in app.assist_me_results.iter().enumerate() {
                    render_source_card(ui, idx + 1, source);
                    ui.add_space(10.0);
                }
            });
        } else if app.assist_me_query.is_empty() {
            render_suggestions(ui, app);
        } else {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.label("❌ Aucune source trouvée pour cette question");
                ui.label("💡 Essayez de reformuler ou d'utiliser d'autres mots-clés");
            });
        }
    });
}

fn render_suggestions(ui: &mut egui::Ui, app: &mut XFinderApp) {
    ui.vertical_centered(|ui| {
        ui.add_space(40.0);
        ui.heading("💡 Exemples de questions");
        ui.add_space(20.0);

        let suggestions = vec![
            "Trouve mes factures EDF de 2024",
            "Quels sont les contrats signés ce mois ?",
            "Emails avec pièces jointes importantes",
            "Documents RGPD modifiés récemment",
            "Budget formation validé en janvier",
        ];

        for suggestion in suggestions {
            if ui.button(format!("💬 {}", suggestion)).clicked() {
                app.assist_me_query = suggestion.to_string();
                app.perform_vector_search();
            }
            ui.add_space(5.0);
        }

        ui.add_space(30.0);
        ui.separator();
        ui.add_space(10.0);

        // Bouton d'indexation manuelle
        ui.horizontal(|ui| {
            if ui.button("🚀 Démarrer l'indexation sémantique").clicked() {
                // Trigger semantic indexing
                app.start_vector_indexing();
            }

            if app.vector_indexing_in_progress.load(std::sync::atomic::Ordering::Relaxed) {
                let indexed = app.vector_indexed_count.load(std::sync::atomic::Ordering::Relaxed);
                let total = app.vector_total_files.load(std::sync::atomic::Ordering::Relaxed);
                let chunks = app.vector_total_chunks.load(std::sync::atomic::Ordering::Relaxed);

                ui.vertical(|ui| {
                    // Phase 1: Scan en cours (total = 0)
                    if total == 0 {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("🔍 Scan des fichiers en cours...");
                        });
                    } else {
                        // Phase 2: Indexation avec progress bar
                        let progress = if total > 0 { indexed as f32 / total as f32 } else { 0.0 };
                        let progress_text = format!("📊 {}/{} fichiers ({} chunks) - {:.1}%",
                                                    indexed, total, chunks, progress * 100.0);

                        ui.add(egui::ProgressBar::new(progress)
                            .text(progress_text)
                            .animate(true));
                    }
                });

                // Forcer le rafraîchissement régulier de l'UI pendant l'indexation
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
        });

        ui.add_space(10.0);

        // Info sur Assist Me
        ui.label("ℹ️ Mode Assist Me - Recherche sémantique");
        ui.label("Posez des questions en langage naturel pour trouver des documents pertinents.");
        ui.label("L'IA analyse le contenu de vos fichiers pour comprendre le sens de votre question.");
    });
}

fn render_source_card(ui: &mut egui::Ui, index: usize, source: &crate::app::AssistMeSource) {
    egui::Frame::none()
        .fill(ui.visuals().faint_bg_color)
        .inner_margin(egui::Margin::same(12.0))
        .rounding(egui::Rounding::same(6.0))
        .stroke(egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color))
        .show(ui, |ui| {
            // Header : Score + Filename
            ui.horizontal(|ui| {
                // Score badge
                let score_color = if source.score > 0.8 {
                    egui::Color32::from_rgb(40, 167, 69) // vert
                } else if source.score > 0.6 {
                    egui::Color32::from_rgb(255, 193, 7) // orange
                } else {
                    egui::Color32::from_rgb(220, 53, 69) // rouge
                };

                ui.label(
                    egui::RichText::new(format!("#{} • {:.0}%", index, source.score * 100.0))
                        .color(score_color)
                        .strong()
                );

                ui.separator();

                // Filename (cliquable)
                if ui.link(egui::RichText::new(&source.filename).strong()).clicked() {
                    // Ouvrir le fichier
                    let _ = opener::open(&source.file_path);
                }
            });

            ui.add_space(8.0);

            // Excerpt (extrait du chunk)
            ui.label(
                egui::RichText::new(&source.excerpt)
                    .italics()
                    .color(ui.visuals().text_color())
            );

            ui.add_space(8.0);

            // Footer : Actions
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("📁 {}", &source.file_path))
                        .small()
                        .color(ui.visuals().weak_text_color())
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("📂 Dossier").clicked() {
                        // Ouvrir le dossier parent
                        if let Some(parent) = std::path::Path::new(&source.file_path).parent() {
                            let _ = opener::open(parent);
                        }
                    }
                });
            });
        });
}
