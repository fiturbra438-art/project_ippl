from unittest.mock import MagicMock, patch

import pytest
from fastapi.testclient import TestClient

from app.database import get_db
from app.main import app
from app.security import Claims, get_claims
from app.services import insight_ai


def _claims(role: str) -> Claims:
    return Claims(
        sub=f"{role}@test.local",
        user_id=20,
        role=role,
        owner_id=10,
        tier="pro",
        exp=9999999999,
    )


@pytest.mark.parametrize("role", ["kasir", "admin_gudang"])
def test_non_privileged_roles_blocked_from_ai_bi_endpoints(role: str):
    app.dependency_overrides[get_claims] = lambda: _claims(role)
    app.dependency_overrides[get_db] = lambda: MagicMock()
    try:
        client = TestClient(app)
        assert client.post("/api/ai/chat", json={"message": "Cek omzet"}).status_code == 403
        assert client.get("/api/ai/conversations").status_code == 403
        assert client.get("/api/ai/conversations/1/messages").status_code == 403
        assert client.get("/api/ai/reallocation").status_code == 403
        assert (
            client.post(
                "/api/ai/what-if",
                json={"unit_sumber_id": 1, "unit_tujuan_id": 2, "persen_alokasi": 20},
            ).status_code
            == 403
        )
    finally:
        app.dependency_overrides.clear()


def test_build_reply_commits_before_llm_io_and_refunds_on_failure():
    events: list[str] = []
    db = MagicMock()
    db.commit.side_effect = lambda: events.append("commit")

    # 1. Sukses: commit reservasi kuota terjadi SEBELUM panggilan generate_reply
    exec_results = [
        MagicMock(),  # SET LOCAL lock_timeout
        MagicMock(),  # SET LOCAL statement_timeout
        MagicMock(scalar_one_or_none=MagicMock(return_value=19)),  # UPDATE quota
        MagicMock(scalar_one=MagicMock(return_value=77)),  # INSERT session
        MagicMock(mappings=MagicMock(return_value=MagicMock(all=MagicMock(return_value=[])))),  # history
        MagicMock(),  # INSERT chat_messages
    ]
    db.execute.side_effect = exec_results

    with patch.object(
        insight_ai,
        "business_context",
        return_value={"summary": {}, "units_first_20": [], "low_stock_first_20": []},
    ), patch.object(
        insight_ai,
        "generate_reply",
        side_effect=lambda *a, **k: (events.append("llm"), ("Jawaban AI", "gemini"))[1],
    ):
        res = insight_ai.build_reply(db, _claims("owner"), "Ringkas omzet")

    assert res["conversation_id"] == 77
    assert res["remaining_quota"] == 19
    assert events == ["commit", "llm", "commit"]

    # 2. Gagal LLM: kuota di-refund (+1) setelah ProviderUnavailable
    refund_sqls: list[str] = []
    db2 = MagicMock()
    exec_results_2 = [
        MagicMock(),  # lock_timeout
        MagicMock(),  # statement_timeout
        MagicMock(scalar_one_or_none=MagicMock(return_value=18)),  # UPDATE quota - 1
        MagicMock(scalar_one=MagicMock(return_value=78)),  # INSERT session
        MagicMock(mappings=MagicMock(return_value=MagicMock(all=MagicMock(return_value=[])))),  # history
        MagicMock(),  # UPDATE quota + 1 (kompensasi)
    ]

    def _track_execute(stmt, *args, **kwargs):
        refund_sqls.append(str(stmt))
        return exec_results_2.pop(0)

    db2.execute.side_effect = _track_execute

    with patch.object(
        insight_ai,
        "business_context",
        return_value={"summary": {}, "units_first_20": [], "low_stock_first_20": []},
    ), patch.object(
        insight_ai,
        "generate_reply",
        side_effect=insight_ai.ProviderUnavailable(),
    ):
        with pytest.raises(insight_ai.ProviderUnavailable):
            insight_ai.build_reply(db2, _claims("owner"), "Ringkas omzet")

    assert any("+ 1" in sql for sql in refund_sqls)
