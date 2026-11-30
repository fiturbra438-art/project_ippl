import os
import types
import unittest
from unittest.mock import MagicMock, patch

from pydantic import ValidationError

from app.schemas.ai import ChatAiRequest
from app.services.insight_ai import (
    DEFAULT_GEMINI_MODEL,
    ProviderUnavailable,
    bounded_setting,
    generate_reply,
    normalize_gemini_model,
)


class ChatTests(unittest.TestCase):
    def test_message_alias(self):
        self.assertEqual(ChatAiRequest(pesan="hello").chat_message(), "hello")
        self.assertEqual(ChatAiRequest(message="hello").chat_message(), "hello")

    def test_invalid_messages(self):
        for payload in (
            {},
            {"message": " "},
            {"message": "a", "pesan": "b"},
            {"message": "a", "conversation_id": 0},
        ):
            with self.assertRaises(ValidationError):
                ChatAiRequest(**payload)

    def test_disabled_mode_is_explicit(self):
        with patch.dict(os.environ, {"AI_CHAT_MODE": "disabled"}, clear=False):
            reply, source = generate_reply(
                "hello",
                [],
                {
                    "summary": {"units": 1, "products": 2, "revenue": 30000},
                    "low_stock_first_20": [],
                },
            )
        self.assertIn("dinonaktifkan", reply)
        self.assertEqual(source, "deterministic-disabled")

    def test_missing_credentials_never_fallback_when_explicit_mode(self):
        with patch.dict(
            os.environ,
            {"AI_CHAT_MODE": "openai", "AI_API_KEY": "", "GEMINI_API_KEY": ""},
            clear=False,
        ):
            with self.assertRaises(ProviderUnavailable):
                generate_reply("hello", [], {})

        with patch.dict(
            os.environ,
            {"AI_CHAT_MODE": "gemini", "GEMINI_API_KEY": "", "AI_API_KEY": ""},
            clear=False,
        ):
            with self.assertRaises(ProviderUnavailable):
                generate_reply("hello", [], {})

    def test_deprecated_gemini_model_is_upgraded_to_default(self):
        self.assertEqual(normalize_gemini_model(""), DEFAULT_GEMINI_MODEL)
        self.assertEqual(normalize_gemini_model("gemini-2.5-flash"), DEFAULT_GEMINI_MODEL)
        self.assertEqual(normalize_gemini_model("gemini-2.0-pro"), DEFAULT_GEMINI_MODEL)
        self.assertEqual(normalize_gemini_model("gemini-1.5-flash"), DEFAULT_GEMINI_MODEL)
        self.assertEqual(
            normalize_gemini_model("gemini-3.5-flash-lite"), "gemini-3.5-flash-lite"
        )

    def test_gemini_mode_calls_interactions_api_with_steps_and_store_false(self):
        fake_interaction = types.SimpleNamespace(
            output_text="Omzet bersih Anda Rp 500.000 dengan stok aman."
        )
        fake_client = MagicMock()
        fake_client.interactions.create.return_value = fake_interaction

        with patch("google.genai.Client", return_value=fake_client) as mock_ctor:
            with patch.dict(
                os.environ,
                {
                    "AI_CHAT_MODE": "gemini",
                    "GEMINI_API_KEY": "test_dummy_key_not_real",
                    "GEMINI_MODEL": "gemini-3.1-flash-lite",
                    "GEMINI_THINKING_LEVEL": "minimal",
                    "AI_MAX_TOKENS": "512",
                },
                clear=False,
            ):
                reply, source = generate_reply(
                    "Bagaimana performa bisnis hari ini?",
                    [
                        {"role": "user", "content": "Halo"},
                        {"role": "assistant", "content": "Halo, silakan tanya."},
                    ],
                    {
                        "summary": {"units": 2, "products": 10, "revenue": 500000},
                        "units_first_20": [],
                        "low_stock_first_20": [],
                    },
                )

        self.assertEqual(reply, "Omzet bersih Anda Rp 500.000 dengan stok aman.")
        self.assertEqual(source, "gemini:gemini-3.1-flash-lite")
        mock_ctor.assert_called_once()
        call_kwargs = fake_client.interactions.create.call_args.kwargs
        self.assertEqual(call_kwargs["model"], "gemini-3.1-flash-lite")
        self.assertFalse(call_kwargs["store"])
        self.assertEqual(
            call_kwargs["generation_config"],
            {"max_output_tokens": 512, "thinking_level": "minimal"},
        )
        self.assertEqual(len(call_kwargs["input"]), 3)
        self.assertEqual(call_kwargs["input"][0]["type"], "user_input")
        self.assertEqual(call_kwargs["input"][1]["type"], "model_output")
        self.assertEqual(call_kwargs["input"][2]["type"], "user_input")

    def test_auto_mode_uses_postgres_analytics_when_key_unset(self):
        with patch.dict(
            os.environ,
            {"AI_CHAT_MODE": "auto", "GEMINI_API_KEY": "", "AI_API_KEY": ""},
            clear=False,
        ):
            reply, source = generate_reply(
                "cek stok kritis",
                [],
                {
                    "summary": {"units": 1, "products": 4, "revenue": 100000},
                    "units_first_20": [],
                    "low_stock_first_20": [
                        {"name": "Kopi Arabika", "unit_name": "Cabang 1", "qty": 2, "min_stock": 5}
                    ],
                },
            )
        self.assertEqual(source, "postgresql-analytics")
        self.assertIn("Kopi Arabika", reply)

    def test_auto_mode_falls_back_when_gemini_fails(self):
        fake_client = MagicMock()
        fake_client.interactions.create.side_effect = RuntimeError("boom")
        with patch("google.genai.Client", return_value=fake_client):
            with patch.dict(
                os.environ,
                {"AI_CHAT_MODE": "auto", "GEMINI_API_KEY": "fake", "AI_API_KEY": ""},
                clear=False,
            ):
                reply, source = generate_reply(
                    "halo",
                    [],
                    {"summary": {"units": 1, "products": 1, "revenue": 0}, "units_first_20": [], "low_stock_first_20": []},
                )
        self.assertEqual(source, "postgresql-analytics")

    def test_bounds(self):
        with patch.dict(os.environ, {"TEST_LIMIT": "999"}, clear=False):
            self.assertEqual(bounded_setting("TEST_LIMIT", 20, 1, 25), 25)


if __name__ == "__main__":
    unittest.main()
