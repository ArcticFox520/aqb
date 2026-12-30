"""Standalone OCR invocation used by the parent process timeout wrapper."""
from __future__ import annotations

import argparse
import json
from pathlib import Path

from app.document_parser.ocr import OCRService, OCRUnavailableError


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--image", required=True)
    parser.add_argument("--config", required=True)
    args = parser.parse_args()
    try:
        service = OCRService.from_config(json.loads(args.config))
        result = service.recognize(Path(args.image))
    except OCRUnavailableError as exc:
        payload = {"ok": False, "kind": "unavailable", "message": str(exc)}
    except Exception as exc:
        payload = {"ok": False, "kind": "error", "message": str(exc)}
    else:
        payload = {
            "ok": True,
            "text": result.text,
            "confidence": result.confidence,
            "backend": result.backend,
        }
    print(json.dumps(payload, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
