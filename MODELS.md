# 🧠 Gestion des Modèles d'Embeddings - XFinder

## 📖 Vue d'ensemble

XFinder supporte **plusieurs modèles d'embeddings** pour la recherche sémantique. Vous pouvez facilement **télécharger** et **switcher** entre différents modèles selon vos besoins.

## 📁 Structure des modèles

```
models/
  ├── all-MiniLM-L6-v2/              # Modèle rapide (anglais)
  │   ├── model.onnx
  │   ├── tokenizer.json
  │   └── config.json
  │
  ├── paraphrase-multilingual-MiniLM-L12-v2/  # Modèle multilingue (FR+EN)
  │   ├── model.onnx
  │   ├── tokenizer.json
  │   └── config.json
  │
  └── models_config.toml             # Configuration (quel modèle actif ?)
```

## 🚀 Démarrage rapide

### 1. Télécharger le modèle multilingue (recommandé)

```bash
# Installer les dépendances Python
cd scripts
pip install -r requirements.txt

# Télécharger le modèle multilingue (FR+EN)
python download_model.py
```

### 2. Activer le nouveau modèle

**Option A : Via la configuration utilisateur**

Éditez `C:\Users\<VotreNom>\.xfinder_index\config.toml` :

```toml
[assist_me]
model_path = "models/paraphrase-multilingual-MiniLM-L12-v2"
```

**Option B : Via l'interface (TODO)**

_Une interface pour changer de modèle sera ajoutée prochainement dans Paramètres > Assist Me_

### 3. Réindexer vos fichiers

1. Ouvrez xfinder
2. Allez dans **Assist Me** 🤖
3. Cliquez sur **"📚 Indexer maintenant"**

---

## 📊 Comparaison des modèles

| Modèle | Taille | Vitesse | Langues | Qualité FR | Dimension |
|--------|--------|---------|---------|-----------|-----------|
| **all-MiniLM-L6-v2** | 90 MB | ⚡⚡⚡⚡⚡ | EN | ⭐⭐ | 384 |
| **paraphrase-multilingual-MiniLM-L12-v2** | 118 MB | ⚡⚡⚡⚡ | FR+EN+50 langues | ⭐⭐⭐⭐ | 384 |
| **multilingual-e5-base** | 278 MB | ⚡⚡⚡ | 100+ langues | ⭐⭐⭐⭐⭐ | 768 |
| **LaBSE** | 470 MB | ⚡⚡ | 109 langues | ⭐⭐⭐⭐⭐ | 768 |

---

## 📥 Télécharger d'autres modèles

### Modèle multilingue de qualité maximale

```bash
python scripts/download_model.py intfloat/multilingual-e5-base
```

⚠️ **Attention** : Ce modèle utilise 768 dimensions (vs 384 actuellement). Vous devrez modifier le code Rust pour supporter cette dimension.

### Modèle Google haute précision

```bash
python scripts/download_model.py sentence-transformers/LaBSE
```

### Modèle optimisé pour RAG avec LLM

```bash
python scripts/download_model.py sentence-transformers/sentence-t5-base
```

---

## 🔧 Configuration avancée

### Fichier de configuration principal

**Emplacement** : `C:\Users\<VotreNom>\.xfinder_index\config.toml`

```toml
[assist_me]
enabled = true
model_path = "models/paraphrase-multilingual-MiniLM-L12-v2"
auto_index_new_files = true
batch_size = 10
```

### Fichier de description des modèles

**Emplacement** : `models/models_config.toml`

Ce fichier liste tous les modèles disponibles avec leurs métadonnées :

```toml
[active]
model = "paraphrase-multilingual-MiniLM-L12-v2"

[models.paraphrase-multilingual-MiniLM-L12-v2]
name = "paraphrase-multilingual-MiniLM-L12-v2"
display_name = "Multilingual MiniLM L12 (FR+EN)"
path = "models/paraphrase-multilingual-MiniLM-L12-v2"
dimension = 384
languages = ["fr", "en", "de", "es", "it", "nl", "pl", "pt", "ru", "zh"]
speed = "fast"
quality = "very_good"
```

---

## 🗑️ Supprimer un modèle

```bash
# Supprimer le dossier du modèle
rm -rf models/all-MiniLM-L6-v2
```

Ou sur Windows :
```cmd
rmdir /s /q models\all-MiniLM-L6-v2
```

---

## 🔄 Workflow complet

### 1. Ajouter un nouveau modèle

```bash
# Télécharger
python scripts/download_model.py <nom-du-modele>

# Le modèle sera placé dans models/<nom-du-modele>/
```

### 2. Activer le nouveau modèle

Éditez `C:\Users\<VotreNom>\.xfinder_index\config.toml` :

```toml
[assist_me]
model_path = "models/<nom-du-modele>"
```

### 3. Redémarrer xfinder

Fermez et relancez l'application pour charger le nouveau modèle.

### 4. Réindexer

1. Mode **Assist Me** 🤖
2. **"📚 Indexer maintenant"**

---

## 🆘 Dépannage

### Le modèle ne charge pas

**Vérifiez que les fichiers existent** :

```bash
ls models/<nom-du-modele>/model.onnx
ls models/<nom-du-modele>/tokenizer.json
```

**Vérifiez la config** :

```bash
cat C:\Users\<VotreNom>\.xfinder_index\config.toml
```

### Erreur de dimension

Si vous obtenez une erreur sur la dimension des embeddings, c'est que le nouveau modèle utilise une dimension différente (ex: 768 vs 384).

**Solution** : Utiliser un modèle avec dimension 384 (comme `paraphrase-multilingual-MiniLM-L12-v2`).

### Python dépendances manquantes

```bash
cd scripts
pip install -r requirements.txt
```

---

## 🚧 TODO - Prochaines fonctionnalités

- [ ] **UI pour changer de modèle** : Dropdown dans Paramètres > Assist Me
- [ ] **Support dimension 768** : Modifier le code pour supporter d'autres dimensions
- [ ] **Téléchargement depuis l'app** : Télécharger des modèles directement depuis xfinder
- [ ] **Score minimum** : Filtrer les résultats avec score < 0.5
- [ ] **Modèles quantifiés** : Support Q8/Q4 pour réduire la taille
- [ ] **Modèles optimisés CPU** : Support des variantes optimisées ONNX

---

## 📚 Ressources

- [Hugging Face Models](https://huggingface.co/models?pipeline_tag=sentence-similarity&sort=trending)
- [MTEB Leaderboard](https://huggingface.co/spaces/mteb/leaderboard) - Classement des modèles
- [Sentence Transformers Docs](https://www.sbert.net/)

---

## 💡 Recommandations par usage

### 🇫🇷 Français uniquement
→ **camembert-base** ou **paraphrase-multilingual-MiniLM-L12-v2**

### 🌍 Multilingue (FR+EN)
→ **paraphrase-multilingual-MiniLM-L12-v2** (recommandé)

### 🚀 Vitesse maximale
→ **all-MiniLM-L6-v2** (anglais uniquement)

### 🎯 Qualité maximale
→ **multilingual-e5-large** ou **LaBSE**

### 🤖 Intégration LLM future (RAG)
→ **sentence-t5-base** ou **multilingual-e5-base**
