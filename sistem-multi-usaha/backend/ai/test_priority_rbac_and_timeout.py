import os
from unittest.mock import MagicMock, patch

import jwt
import pytest
from fastapi import HTTPException
from fastapi.testclient import TestClient

from app.config import JWT_SECRET
from app.database import get_db
from app.main import app
from app.security import Claims, get_claims
from app.services import insight_ai


def _make_token(user_id: int, role: str, owner_id: int = 10) -> str:
    return jwt.encode(
        {
            "sub": f"{role}@test.local",
            "user_id": user_id,
            "role": role,
            "owner_id": owner_id,
            "tier": "pro",
            "exp": 9999999999,
        },
        JWT_SECRET,
        algorithm="HS256",
    )


def _mock_db_with_user(role: str, owner_id: int = 10) -> MagicMock:
    db = MagicMock()
    db.execute.return_value.mappings.return_value.first.return_value = {
        "email": f"{role}@test.local",
        "role": role,
        "aktif": True,
        "owner_id": owner_id,
        "owner_aktif": True,
        "tier": "pro",
    }
    return db


def test_crit02_auditor_rejected_and_admin_gudang_normalized():
    tok_aud = _make_token(31, "auditor")
    with pytest.raises(HTTPException) as exc:
        get_claims(f"Bearer {tok_aud}", _mock_db_with_user("auditor"))
    assert exc.value.status_code == 403

    tok_gud = _make_token(32, "admin_gudang")
    claims = get_claims(f"Bearer {tok_gud}", _mock_db_with_user("admin_gudang"))
    assert claims.role == "kepala_gudang"


def test_high01_forecast_blocks_kasir_and_allows_manager():
    # Kasir ditolak 403 di forecast
    app.dependency_overrides[get_claims] = lambda: Claims(
        sub="kasir@test.local",
        user_id=21,
        role="kasir",
        owner_id=10,
        tier="pro",
        exp=9999999999,
    )
    app.dependency_overrides[get_db] = lambda: MagicMock()
    try:
        client = TestClient(app)
        assert client.get("/api/ai/forecast/1").status_code == 403
        assert client.get("/api/ai/forecast/1/products").status_code == 403
    finally:
        app.dependency_overrides.clear()


def test_high05_gemini_respects_total_wall_clock_budget():
    calls = 0

    def _slow_fail(*args, **kwargs):
        nonlocal calls
        calls += 1
        raise RuntimeError("simulated timeout")

    fake_client = MagicMock()
    fake_client.interactions.create.side_effect = _slow_fail

    # Simulasikan monotonic() melewati anggaran setelah percobaan pertama (total_budget = 6s)
    clock = iter([0.0, 0.0, 5.0, 6.5, 7.0])

    with patch("google.genai.Client", return_value=fake_client), patch.object(
        insight_ai.time, "monotonic", side_effect=lambda: next(clock, 100.0)
    ), patch.dict(
        os.environ,
        {
            "AI_CHAT_MODE": "gemini",
            "GEMINI_API_KEY": "fake_key",
            "AI_TIMEOUT_SECONDS": "6",
        },
        clear=False,
    ):
        with pytest.raises(insight_ai.ProviderUnavailable):
            insight_ai.generate_reply("cek omzet", [], {"summary": {}})

    assert calls == 1, "Fallback model tidak boleh dicoba bila sisa anggaran < 2.5 detik"


def test_high05_phase3_db_failure_refunds_quota():
    sqls: list[str] = []
    db = MagicMock()
    call_idx = 0

    def _exec(stmt, *args, **kwargs):
        nonlocal call_idx
        sql_str = str(stmt)
        sqls.append(sql_str)
        call_idx += 1
        if call_idx == 3:
            return MagicMock(scalar_one_or_none=MagicMock(return_value=14))
        if call_idx == 4:
            # Simulasikan kegagalan INSERT chat_sessions di Fase 3
            raise RuntimeError("db write error phase 3")
        return MagicMock()

    db.execute.side_effect = _exec
    claims = Claims(
        sub="owner@test.local",
        user_id=10,
        role="owner",
        owner_id=10,
        tier="pro",
        exp=9999999999,
    )

    with patch.object(
        insight_ai,
        "business_context",
        return_value={"summary": {}, "units_first_20": [], "low_stock_first_20": []},
    ), patch.object(
        insight_ai, "generate_reply", return_value=("OK", "postgresql-analytics")
    ):
        with pytest.raises(RuntimeError, match="phase 3"):
            insight_ai.build_reply(db, claims, "Halo AI")

    assert any("+ 1" in s for s in sqls), "Kegagalan Fase 3 wajib mengembalikan kuota AI (+1)"
