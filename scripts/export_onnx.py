#!/usr/bin/env python3
"""
Export sentence-transformers model to ONNX format
Usage: python scripts/export_onnx.py
"""

import os
import sys

def main():
    try:
        print("📦 Installing dependencies...")
        os.system("pip install -q transformers optimum[onnxruntime] sentence-transformers")
        
        print("\n🔄 Exporting all-MiniLM-L6-v2 to ONNX...")
        
        from optimum.onnxruntime import ORTModelForFeatureExtraction
        from transformers import AutoTokenizer
        
        model_name = "sentence-transformers/all-MiniLM-L6-v2"
        output_dir = "models"
        
        # Create output directory
        os.makedirs(output_dir, exist_ok=True)
        
        # Export model to ONNX
        print(f"  → Loading {model_name}...")
        model = ORTModelForFeatureExtraction.from_pretrained(
            model_name,
            export=True,
        )
        
        # Save ONNX model
        print(f"  → Saving to {output_dir}/")
        model.save_pretrained(output_dir)
        
        # Export tokenizer
        print("  → Exporting tokenizer...")
        tokenizer = AutoTokenizer.from_pretrained(model_name)
        tokenizer.save_pretrained(output_dir)
        
        print("\n✅ Export completed successfully!")
        print(f"\nFiles created:")
        print(f"  📄 {output_dir}/model.onnx (~80 MB)")
        print(f"  📄 {output_dir}/tokenizer.json")
        print(f"  📄 {output_dir}/config.json")
        
        # Verify files exist
        onnx_file = os.path.join(output_dir, "model.onnx")
        tokenizer_file = os.path.join(output_dir, "tokenizer.json")
        
        if os.path.exists(onnx_file) and os.path.exists(tokenizer_file):
            size_mb = os.path.getsize(onnx_file) / (1024 * 1024)
            print(f"\n✅ ONNX model size: {size_mb:.1f} MB")
            print("🎯 Ready to use with xfinder!")
        else:
            print("\n❌ Error: Files not found!")
            sys.exit(1)
            
    except ImportError as e:
        print(f"\n❌ Import error: {e}")
        print("\n📌 Please install dependencies:")
        print("   pip install transformers optimum[onnxruntime] sentence-transformers")
        sys.exit(1)
    except Exception as e:
        print(f"\n❌ Error: {e}")
        sys.exit(1)

if __name__ == "__main__":
    main()
