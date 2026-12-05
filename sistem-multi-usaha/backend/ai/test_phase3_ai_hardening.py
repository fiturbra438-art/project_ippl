import importlib
import sys
from contextlib import contextmanager
from unittest.mock import MagicMock

import pytest
from fastapi.testclient import TestClient

from app.services import anomaly, forecasting


def _reload_main():
    for mod in ("app.config", "app.main"):
        if mod in sys.modules:
            importlib.reload(sys.modules[mod])
        else:
            importlib.import_module(mod)
    import app.main as main_mod

    return main_mod


def test_production_rejects_short_jwt_and_wildcard_cors(monkeypatch):
    monkeypatch.setenv("APP_ENV", "production")
    monkeypatch.setenv("DATABASE_URL", "postgresql://user:pass@localhost:5432/testdb")
    monkeypatch.setenv("CORS_ORIGIN", "https://app.example.com")
    monkeypatch.setenv("JWT_SECRET", "short-secret")

    try:
        with pytest.raises(RuntimeError, match="JWT_SECRET"):
            _reload_main()

        monkeypatch.setenv("JWT_SECRET", "s" * 40)
        monkeypatch.setenv("CORS_ORIGIN", "*")
        with pytest.raises(RuntimeError, match="CORS_ORIGIN"):
            _reload_main()
    finally:
        monkeypatch.setenv("APP_ENV", "development")
        monkeypatch.setenv("JWT_SECRET", "s" * 40)
        monkeypatch.setenv("CORS_ORIGIN", "http://localhost:8000")
        _reload_main()


def test_security_headers_present():
    main_mod = _reload_main()
    client = TestClient(main_mod.app)
    resp = client.get("/")
    assert resp.status_code == 200
    assert resp.headers.get("x-content-type-options") == "nosniff"
    assert resp.headers.get("x-frame-options") == "DENY"


def test_generate_reallocation_decrements_surplus_across_multiple_deficits():
    # 1 surplus unit (qty=100, min=5, sold=30 -> avg_daily=1, days_cover=100 -> excess=70)
    # 2 deficit units (qty=2, sold=60 -> avg_daily=2, days_cover=1 -> each needs 12)
    fake_rows = [
        {
            "product_id": 10,
            "nama_produk": "Kopi Arabika",
            "harga_beli": 20000.0,
            "unit_id": 1,
            "nama_unit": "Gudang Pusat",
            "qty": 100,
            "min_stock": 5,
            "qty_30d": 30.0,
        },
        {
            "product_id": 10,
            "nama_produk": "Kopi Arabika",
            "harga_beli": 20000.0,
            "unit_id": 2,
            "nama_unit": "Cabang Utara",
            "qty": 2,
            "min_stock": 5,
            "qty_30d": 60.0,
        },
        {
            "product_id": 10,
            "nama_produk": "Kopi Arabika",
            "harga_beli": 20000.0,
            "unit_id": 3,
            "nama_unit": "Cabang Selatan",
            "qty": 2,
            "min_stock": 5,
            "qty_30d": 60.0,
        },
    ]

    mock_db = MagicMock()
    mock_db.execute.return_value.mappings.return_value.all.return_value = fake_rows

    recs = forecasting.generate_reallocation(mock_db, owner_id=1)
    assert len(recs) == 2
    assert {r["unit_tujuan_id"] for r in recs} == {2, 3}
    assert all(r["jumlah_pindah"] == 12 for r in recs)

    # Verify total moved never exceeds surplus excess (e.g., if surplus only has 15 excess)
    fake_rows[0]["qty"] = 45  # avg_daily=1 -> excess = 15
    recs_capped = forecasting.generate_reallocation(mock_db, owner_id=1)
    assert len(recs_capped) == 2
    total_moved = sum(r["jumlah_pindah"] for r in recs_capped)
    assert total_moved == 15


def test_resolved_keys_uses_savepoint_and_returns_empty_on_db_error():
    entered = {"nested": False}

    class _FakeDb:
        @contextmanager
        def begin_nested(self):
            entered["nested"] = True
            yield

        def execute(self, *_args, **_kwargs):
            raise RuntimeError("relation ai_anomaly_resolutions does not exist")

    result = anomaly._resolved_keys(_FakeDb(), owner_id=1)
    assert entered["nested"] is True
    assert result == set()
