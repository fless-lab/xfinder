#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
Script pour télécharger et convertir des modèles d'embeddings en ONNX
Download and convert embedding models to ONNX format
"""

import os
import sys
import argparse
from pathlib import Path

# Fix Windows encoding issues
if sys.platform == 'win32':
    import codecs
    sys.stdout = codecs.getwriter('utf-8')(sys.stdout.buffer, 'strict')
    sys.stderr = codecs.getwriter('utf-8')(sys.stderr.buffer, 'strict')

def check_dependencies():
    """Vérifie que les dépendances sont installées"""
    required = ["transformers", "optimum", "onnx", "onnxruntime"]
    missing = []

    for package in required:
        try:
            __import__(package)
        except ImportError:
            missing.append(package)

    if missing:
        print("❌ Packages manquants. Installez-les avec:")
        print(f"   pip install {' '.join(missing)}")
        return False
    return True

def download_and_convert_model(model_name: str, output_dir: Path, quantize: bool = False):
    """
    Télécharge et convertit un modèle Hugging Face en ONNX

    Args:
        model_name: Nom du modèle sur Hugging Face
        output_dir: Dossier de sortie
        quantize: Quantifier le modèle pour réduire la taille
    """
    from transformers import AutoTokenizer, AutoModel
    from optimum.onnxruntime import ORTModelForFeatureExtraction
    from optimum.onnxruntime.configuration import OptimizationConfig

    print(f"\n{'='*60}")
    print(f"📥 Téléchargement du modèle: {model_name}")
    print(f"{'='*60}\n")

    # Créer le dossier de sortie
    output_dir.mkdir(parents=True, exist_ok=True)

    try:
        # Télécharger le tokenizer
        print("1️⃣  Téléchargement du tokenizer...")
        tokenizer = AutoTokenizer.from_pretrained(model_name)
        tokenizer.save_pretrained(str(output_dir))
        print("   ✅ Tokenizer téléchargé")

        # Télécharger et convertir le modèle en ONNX
        print("\n2️⃣  Téléchargement et conversion du modèle en ONNX...")
        print("   ⏳ Cela peut prendre quelques minutes...")

        model = ORTModelForFeatureExtraction.from_pretrained(
            model_name,
            export=True,
            provider="CPUExecutionProvider"
        )

        # Sauvegarder le modèle ONNX
        model.save_pretrained(str(output_dir))
        print("   ✅ Modèle converti en ONNX")

        # Optionnel: Quantification pour réduire la taille
        if quantize:
            print("\n3️⃣  Quantification du modèle (INT8)...")
            from optimum.onnxruntime import ORTQuantizer
            from optimum.onnxruntime.configuration import AutoQuantizationConfig

            quantizer = ORTQuantizer.from_pretrained(model)
            qconfig = AutoQuantizationConfig.avx512_vnni(is_static=False, per_channel=False)
            quantizer.quantize(save_dir=output_dir, quantization_config=qconfig)
            print("   ✅ Modèle quantifié")

        # Mettre à jour la config globale
        update_models_config(model_name, output_dir, model)

        print(f"\n{'='*60}")
        print(f"✅ Modèle prêt dans: {output_dir}")
        print(f"{'='*60}\n")

        return True

    except Exception as e:
        print(f"\n❌ Erreur lors du téléchargement: {e}")
        return False

def update_models_config(model_name: str, output_dir: Path, model):
    """Met à jour le fichier models/models_config.toml"""
    
    config_path = output_dir.parent / "models_config.toml"
    
    # Déterminer la dimension
    try:
        config = model.config
        dim = config.hidden_size
    except:
        dim = 384
        
    model_key = output_dir.name
    
    # Structure de base si le fichier n'existe pas
    base_config = """# Configuration des modèles d'embeddings pour Assist Me
# Models configuration for Assist Me semantic search

[active]
# Modèle actuellement utilisé / Currently active model
model = "all-MiniLM-L6-v2"

[models.all-MiniLM-L6-v2]
name = "all-MiniLM-L6-v2"
display_name = "MiniLM v2 (Rapide, Anglais)"
path = "models/all-MiniLM-L6-v2"
model_file = "model.onnx"
tokenizer_file = "tokenizer.json"
dimension = 384
languages = ["en"]
description = "Modèle léger et rapide, optimisé pour l'anglais"
"""

    if not config_path.exists():
        with open(config_path, "w", encoding="utf-8") as f:
            f.write(base_config)
            
    # Lire le contenu existant
    with open(config_path, "r", encoding="utf-8") as f:
        content = f.read()
        
    # Vérifier si le modèle existe déjà
    if f"[models.{model_key}]" in content:
        print(f"   ℹ️  Le modèle {model_key} est déjà dans la config")
        return

    # Ajouter le nouveau modèle
    new_entry = f"""
[models.{model_key}]
name = "{model_key}"
display_name = "{model_name.split('/')[-1]}"
path = "models/{model_key}"
model_file = "model.onnx"
tokenizer_file = "tokenizer.json"
dimension = {dim}
languages = ["en", "fr", "multi"] # Supposé multilingue par défaut
description = "Modèle téléchargé depuis {model_name}"
"""

    with open(config_path, "a", encoding="utf-8") as f:
        f.write(new_entry)
        
    print(f"   ✅ Ajouté à models_config.toml")
    
    # Proposer d'activer
    print(f"\n   💡 Pour activer ce modèle, modifiez {config_path} :")
    print(f"      [active]\n      model = \"{model_key}\"")

def main():
    parser = argparse.ArgumentParser(
        description="Télécharge et convertit un modèle d'embeddings en ONNX"
    )
    parser.add_argument(
        "model",
        nargs="?",
        default="sentence-transformers/paraphrase-multilingual-MiniLM-L12-v2",
        help="Nom du modèle Hugging Face (défaut: paraphrase-multilingual-MiniLM-L12-v2)"
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=None,
        help="Dossier de sortie (défaut: models/<nom-du-modèle>)"
    )
    parser.add_argument(
        "--quantize",
        action="store_true",
        help="Quantifier le modèle pour réduire la taille"
    )

    args = parser.parse_args()

    # Déterminer le dossier de sortie
    if args.output_dir:
        output_dir = args.output_dir
    else:
        # Utiliser le nom court du modèle comme nom de dossier
        model_short_name = args.model.split("/")[-1]
        output_dir = Path("models") / model_short_name

    print("""
╔══════════════════════════════════════════════════════════╗
║  XFinder - Téléchargeur de Modèles d'Embeddings         ║
╚══════════════════════════════════════════════════════════╝
""")

    # Vérifier les dépendances
    if not check_dependencies():
        return 1

    # Télécharger et convertir
    success = download_and_convert_model(
        args.model,
        output_dir,
        quantize=args.quantize
    )

    if success:
        config_path = output_dir.parent / "models_config.toml"
        print(f"""
╔══════════════════════════════════════════════════════════╗
║  ✅ Succès ! Le modèle est installé et configuré         ║
╚══════════════════════════════════════════════════════════╝

📝 Pour l'utiliser :
   1. Ouvrez {config_path}
   2. Changez la ligne : model = "{output_dir.name}"
   3. Redémarrez XFinder
""")
        return 0
    else:
        return 1

if __name__ == "__main__":
    sys.exit(main())
