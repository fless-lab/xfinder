# Python Embedded - Guide Complet pour xfinder

**Date:** 2025-11-19  
**Objectif:** Embarquer Python + ML models dans xfinder pour distribution standalone

---

## 🎯 Pourquoi Python Embedded ?

### Problème
xfinder utilise `sentence-transformers` (Python) via PyO3 pour le mode "Assist Me". Sans Python embedded, l'utilisateur doit:
- ❌ Installer Python manuellement
- ❌ Installer pip + packages
- ❌ Gérer les versions/conflits

### Solution: Python Embedded
- ✅ Python inclus dans l'installer
- ✅ Zero configuration utilisateur
- ✅ Portable (USB, déplacement, etc.)
- ✅ Pas de conflit avec Python système

---

## 📦 Structure Python Embedded

```
xfinder/
├── xfinder.exe                    (8 MB - Application Rust)
└── python-embed/                  (150-200 MB - Runtime Python + ML)
    ├── python311.dll              (4 MB - Core Python)
    ├── python.exe                 (100 KB - Interpréteur)
    ├── python311.zip              (5 MB - Stdlib)
    ├── python311._pth             (100 bytes - Config paths)
    │
    ├── Scripts/                   (Scripts Python)
    │   ├── pip.exe
    │   └── pip3.exe
    │
    └── Lib/
        └── site-packages/         (Packages ML)
            ├── sentence_transformers/  (~30 MB)
            ├── torch/                  (~80 MB)
            ├── numpy/                  (~20 MB)
            ├── transformers/           (~15 MB)
            ├── faiss/ ou leann/        (~5-10 MB)
            └── ... (autres dépendances)
```

**Taille totale finale:** ~160-200 MB

---

## 🔧 Setup Python Embedded (Dev)

### Étape 1: Télécharger Python Embedded

```powershell
# Python 3.11.7 Embedded pour Windows x64
$url = "https://www.python.org/ftp/python/3.11.7/python-3.11.7-embed-amd64.zip"
Invoke-WebRequest -Uri $url -OutFile "python-embed.zip"

# Extraire dans le projet
Expand-Archive python-embed.zip -DestinationPath python-embed -Force
cd python-embed
```

**Taille téléchargée:** ~10 MB compressé → ~15 MB extrait

### Étape 2: Configurer python311._pth

**Problème:** Par défaut, Python embedded ne trouve pas `site-packages`.

**Solution:** Modifier `python311._pth`:

```powershell
# Créer le fichier correct
@"
python311.zip
.
Lib\site-packages
import site
"@ | Out-File -FilePath python311._pth -Encoding ascii
```

**Contenu du fichier:**
```
python311.zip
.
Lib\site-packages
import site
```

**Rôle de chaque ligne:**
- `python311.zip` : Stdlib Python (modules built-in)
- `.` : Dossier courant
- `Lib\site-packages` : Packages tiers (pip install)
- `import site` : Active site-packages (CRUCIAL!)

### Étape 3: Installer pip

```powershell
# Télécharger get-pip.py
Invoke-WebRequest -Uri "https://bootstrap.pypa.io/get-pip.py" -OutFile "get-pip.py"

# Installer pip
.\python.exe get-pip.py

# Vérifier
.\python.exe -m pip --version
# Devrait afficher: pip 25.3 from D:\...\Lib\site-packages\pip
```

### Étape 4: Installer dépendances ML

```powershell
# Installer sentence-transformers + vector DB

# Option A: FAISS (stable, recommandé)
.\python.exe -m pip install sentence-transformers faiss-cpu numpy

# Option B: LEANN (compact, mais problèmes Windows)
.\python.exe -m pip install sentence-transformers leann
```

**Temps d'installation:** 5-10 minutes (télécharge ~500 MB)

**Packages installés:**
- `sentence-transformers` : Génération embeddings
- `torch` : Backend ML (PyTorch)
- `transformers` : Modèles Hugging Face
- `numpy` : Calcul matriciel
- `faiss-cpu` ou `leann` : Vector search
- Dépendances: `scipy`, `scikit-learn`, `pillow`, `tqdm`, etc.

### Étape 5: Tester l'installation

```powershell
# Test 1: Python fonctionne
.\python.exe -c "import sys; print(sys.version)"

# Test 2: Sentence-transformers fonctionne
.\python.exe -c "from sentence_transformers import SentenceTransformer; print('OK')"

# Test 3: Charger un modèle
.\python.exe -c "from sentence_transformers import SentenceTransformer; model = SentenceTransformer('all-MiniLM-L6-v2'); print('Model loaded')"

# Test 4: Générer un embedding
.\python.exe -c "from sentence_transformers import SentenceTransformer; model = SentenceTransformer('all-MiniLM-L6-v2'); emb = model.encode('test'); print(f'Embedding dimension: {len(emb)}')"
# Devrait afficher: Embedding dimension: 384
```

---

## 🔗 Integration avec Rust (PyO3)

### Configuration PyO3

**Méthode 1: Variable d'environnement**

```powershell
# Pointer PyO3 vers Python embedded
$env:PYO3_PYTHON = "D:\DataLab\xfinder\python-embed\python.exe"

# Build Rust
cargo build --release
```

**Méthode 2: Fichier `.cargo/config.toml`**

```toml
[env]
PYO3_PYTHON = { value = "python-embed/python.exe", relative = true }
```

**Méthode 3: Runtime dans le code (recommandé pour distribution)**

```rust
// src/main.rs
use std::env;
use std::path::PathBuf;

fn setup_embedded_python() {
    // Déterminer le dossier de l'exe
    let exe_dir = env::current_exe()
        .expect("Cannot get exe path")
        .parent()
        .expect("Cannot get exe parent")
        .to_path_buf();
    
    // Chemin vers Python embedded
    let python_home = exe_dir.join("python-embed");
    
    if python_home.exists() {
        // Configurer PYTHONHOME et PYTHONPATH
        env::set_var("PYTHONHOME", &python_home);
        env::set_var("PYTHONPATH", python_home.join("Lib").join("site-packages"));
        
        println!("✅ Python embedded configured: {}", python_home.display());
    } else {
        eprintln!("⚠️ Python embedded not found at: {}", python_home.display());
    }
}

fn main() {
    // IMPORTANT: Configurer Python AVANT tout usage PyO3
    setup_embedded_python();
    
    // Initialiser PyO3
    pyo3::prepare_freethreaded_python();
    
    // Lancer l'application
    // ...
}
```

---

## 📦 Packaging pour Distribution

### Structure finale de l'installer

```
xfinder-1.0.0/
├── xfinder.exe
├── python-embed/
│   ├── python311.dll
│   ├── python311.zip
│   ├── python311._pth
│   └── Lib/
│       └── site-packages/
│           └── ... (tous les packages)
└── README.txt
```

### Script packaging (PowerShell)

```powershell
# Package xfinder pour distribution

$version = "1.0.0"
$dist_dir = "xfinder-$version"

# 1. Créer structure
New-Item -ItemType Directory -Force -Path $dist_dir

# 2. Copier l'exe
Copy-Item "target/release/xfinder.exe" -Destination $dist_dir

# 3. Copier Python embedded
Copy-Item -Recurse "python-embed" -Destination "$dist_dir/python-embed"

# 4. Nettoyer (optionnel - réduire taille)
Remove-Item -Recurse -Force "$dist_dir/python-embed/Scripts" # Scripts inutiles
Remove-Item -Recurse -Force "$dist_dir/python-embed/__pycache__" -ErrorAction SilentlyContinue

# 5. Créer README
@"
xfinder v$version

Installation:
1. Extraire tous les fichiers
2. Lancer xfinder.exe

Requirement: Windows 10/11 64-bit
Taille: ~160 MB (ML models inclus)
"@ | Out-File -FilePath "$dist_dir/README.txt"

# 6. Compresser (optionnel)
Compress-Archive -Path $dist_dir -DestinationPath "xfinder-$version-windows-x64.zip"

Write-Host "✅ Package créé: xfinder-$version-windows-x64.zip"
```

### Tailles attendues

```
xfinder.exe                        8 MB
python-embed/ (complet)          160 MB
─────────────────────────────────────
Total non compressé              168 MB
Total compressé (.zip)            90 MB  (compression ~45%)
Total MSI installer              100 MB  (avec compression WiX)
```

---

## 🚨 Problèmes Courants

### Problème 1: `No module named pip`

**Cause:** `python311._pth` mal configuré

**Solution:**
```powershell
# Vérifier le fichier
Get-Content python311._pth

# Doit contenir:
python311.zip
.
Lib\site-packages
import site
```

### Problème 2: `ModuleNotFoundError: No module named 'sentence_transformers'`

**Cause:** Packages pas installés ou PYTHONPATH mal configuré

**Solution:**
```powershell
# Réinstaller
.\python.exe -m pip install --force-reinstall sentence-transformers

# Vérifier PYTHONPATH
.\python.exe -c "import sys; print('\n'.join(sys.path))"
```

### Problème 3: `ImportError: DLL load failed`

**Cause:** DLLs manquantes (Visual C++ Runtime)

**Solution:**
- Installer Visual C++ Redistributable 2015-2022
- Ou inclure les DLLs dans `python-embed/`

### Problème 4: LEANN ne s'installe pas sur Windows

**Cause:** `leann-backend-hnsw` n'a pas de wheel Windows pre-compilé

**Solution:** Utiliser FAISS à la place
```powershell
.\python.exe -m pip install faiss-cpu
```

---

## ⚡ Optimisations

### Réduire la taille (si nécessaire)

1. **Torch CPU-only** (au lieu de GPU)
   ```powershell
   .\python.exe -m pip install torch --index-url https://download.pytorch.org/whl/cpu
   ```
   Gain: ~200 MB → ~80 MB

2. **Supprimer fichiers inutiles**
   ```powershell
   # Tests
   Remove-Item -Recurse "$python_embed/Lib/site-packages/*/tests"
   
   # __pycache__
   Get-ChildItem -Recurse -Filter "__pycache__" | Remove-Item -Recurse -Force
   
   # .pyc compilés (regénérés au runtime)
   Get-ChildItem -Recurse -Filter "*.pyc" | Remove-Item -Force
   ```
   Gain: ~10-20 MB

3. **Compression UPX** (exe)
   ```powershell
   upx --best xfinder.exe
   ```
   Gain: 8 MB → 3 MB

### Téléchargement à la demande (Phase 5)

Au lieu d'inclure Python embedded dans l'installer:

```rust
// Pseudo-code
if !python_embedded_exists() {
    show_dialog("Le mode Assist Me nécessite Python ML (150 MB). Télécharger ?");
    if user_accepts {
        download_python_embedded("https://releases.xfinder.com/python-embed-1.0.zip");
        extract_to("python-embed/");
    }
}
```

---

## ✅ Checklist Packaging

- [ ] Python embedded téléchargé et extrait
- [ ] `python311._pth` modifié correctement
- [ ] pip installé
- [ ] sentence-transformers installé
- [ ] faiss-cpu OU leann installé
- [ ] Tests manuels passent
- [ ] PyO3 configuré (PYTHONHOME, PYTHONPATH)
- [ ] Build Rust fonctionne
- [ ] xfinder.exe trouve Python embedded au runtime
- [ ] Package final testé sur machine propre

---

## 📚 Références

- [Python Embedded Windows](https://www.python.org/downloads/windows/)
- [PyO3 Documentation](https://pyo3.rs/)
- [Sentence-Transformers](https://www.sbert.net/)
- [FAISS](https://github.com/facebookresearch/faiss)
- [LEANN](https://github.com/leannai/leann) (si résolu)

---

**Auteur:** xfinder dev team  
**Dernière mise à jour:** 2025-11-19
