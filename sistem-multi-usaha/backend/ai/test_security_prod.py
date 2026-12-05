import importlib
import os
import sys

from fastapi.testclient import TestClient


def test_openapi_and_docs_disabled_in_production(monkeypatch):
    monkeypatch.setenv("APP_ENV", "production")
    monkeypatch.setenv("DATABASE_URL", "postgresql://user:pass@localhost:5432/testdb")
    monkeypatch.setenv("JWT_SECRET", "s" * 40)

    # Reload config & main module under production env
    for mod in ("app.config", "app.main"):
        if mod in sys.modules:
            importlib.reload(sys.modules[mod])
        else:
            importlib.import_module(mod)

    import app.main as main_mod

    try:
        client = TestClient(main_mod.app)
        assert client.get("/docs").status_code == 404
        assert client.get("/redoc").status_code == 404
        assert client.get("/openapi.json").status_code == 404
    finally:
        monkeypatch.setenv("APP_ENV", os.environ.get("APP_ENV", "development"))
        monkeypatch.delenv("APP_ENV", raising=False)
        importlib.reload(sys.modules["app.config"])
        importlib.reload(sys.modules["app.main"])
