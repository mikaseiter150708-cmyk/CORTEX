-- The built-in AI (spec 22 §8, D-075): an account names what kind of provider it is. `builtin` is the
-- model CORTEX brings (billing `free_local`), next to the API providers, a CLI subscription, Ollama
-- and OpenAI-compatible endpoints. The column is new, so its CHECK comes with it; rows written before
-- this version are API accounts, Ollama ones are recognised by their provider name.
ALTER TABLE ai_accounts ADD COLUMN provider_kind TEXT NOT NULL DEFAULT 'api'
  CHECK (provider_kind IN ('api','cli_subscription','ollama','openai_compatible','builtin'));
UPDATE ai_accounts SET provider_kind = 'ollama' WHERE provider = 'ollama';
UPDATE ai_accounts SET provider_kind = 'builtin', billing = 'free_local' WHERE provider = 'builtin';
