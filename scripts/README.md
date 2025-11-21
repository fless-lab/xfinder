# Scripts XFinder

## 📥 Téléchargement de modèles d'embeddings

### Installation des dépendances Python

```bash
pip install -r requirements.txt
```

### Télécharger le modèle multilingue recommandé

```bash
python download_model.py
```

Cela télécharge **paraphrase-multilingual-MiniLM-L12-v2** (Français + Anglais).

### Télécharger un autre modèle

```bash
python download_model.py sentence-transformers/multilingual-e5-base
```

### Options avancées

**Quantification (réduit la taille de ~50%)** :
```bash
python download_model.py --quantize
```

**Dossier de sortie personnalisé** :
```bash
python download_model.py --output-dir ../models/mon-modele
```

## 📋 Modèles recommandés

### Légers et rapides (< 200MB)

| Modèle | Commande | Langues | Qualité |
|--------|----------|---------|---------|
| **paraphrase-multilingual-MiniLM-L12-v2** | `python download_model.py` | FR+EN+50 langues | ⭐⭐⭐⭐ |
| **distiluse-base-multilingual-cased-v2** | `python download_model.py sentence-transformers/distiluse-base-multilingual-cased-v2` | Multilingue | ⭐⭐⭐⭐ |

### Qualité maximale (> 500MB)

| Modèle | Commande | Langues | Qualité |
|--------|----------|---------|---------|
| **multilingual-e5-base** | `python download_model.py intfloat/multilingual-e5-base` | 100+ langues | ⭐⭐⭐⭐⭐ |
| **LaBSE** | `python download_model.py sentence-transformers/LaBSE` | 109 langues | ⭐⭐⭐⭐⭐ |

## 🔄 Changer de modèle dans xfinder

1. Téléchargez le nouveau modèle avec le script
2. Ouvrez xfinder
3. Allez dans **Paramètres** ⚙️
4. Section **Assist Me**
5. Sélectionnez le modèle dans le menu déroulant
6. Cliquez sur **Réindexer** pour recréer l'index avec le nouveau modèle

## 🗑️ Supprimer un modèle

Supprimez simplement le dossier dans `models/` :
```bash
rm -rf models/nom-du-modele
```

## 📊 Comparaison des modèles

| Critère | all-MiniLM-L6-v2 | paraphrase-multilingual-MiniLM-L12-v2 | multilingual-e5-base |
|---------|------------------|----------------------------------------|----------------------|
| **Taille** | 90 MB | 118 MB | 278 MB |
| **Vitesse** | 🟢🟢🟢🟢🟢 | 🟢🟢🟢🟢 | 🟢🟢🟢 |
| **Anglais** | ⭐⭐⭐⭐⭐ | ⭐⭐⭐⭐ | ⭐⭐⭐⭐⭐ |
| **Français** | ⭐⭐ | ⭐⭐⭐⭐ | ⭐⭐⭐⭐⭐ |
| **Dimension** | 384 | 384 | 768 |
