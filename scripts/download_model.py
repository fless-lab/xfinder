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

        # Créer le fichier info.toml
        create_model_info(model_name, output_dir, model)

        print(f"\n{'='*60}")
        print(f"✅ Modèle prêt dans: {output_dir}")
        print(f"{'='*60}\n")

        return True

    except Exception as e:
        print(f"\n❌ Erreur lors du téléchargement: {e}")
        return False

def create_model_info(model_name: str, output_dir: Path, model):
    """Crée un fichier info.toml avec les métadonnées du modèle"""

    # Déterminer la dimension des embeddings
    try:
        config = model.config
        dim = config.hidden_size
    except:
        dim = 384  # valeur par défaut

    info_content = f"""# Informations sur le modèle
[model]
name = "{model_name}"
source = "Hugging Face"
dimension = {dim}
created_by = "download_model.py"

[usage]
# Pour utiliser ce modèle, modifiez models/models_config.toml :
# active.model = "{model_name.split('/')[-1]}"
"""

    info_path = output_dir / "info.toml"
    with open(info_path, "w", encoding="utf-8") as f:
        f.write(info_content)

    print(f"   ℹ️  Fichier info.toml créé")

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
        print("""
╔══════════════════════════════════════════════════════════╗
║  ✅ Succès ! Le modèle est prêt à être utilisé           ║
╚══════════════════════════════════════════════════════════╝

📝 Prochaines étapes :
   1. Ouvrez xfinder
   2. Allez dans Paramètres > Assist Me
   3. Sélectionnez le nouveau modèle
   4. Réindexez vos fichiers
""")
        return 0
    else:
        return 1

if __name__ == "__main__":
    sys.exit(main())
