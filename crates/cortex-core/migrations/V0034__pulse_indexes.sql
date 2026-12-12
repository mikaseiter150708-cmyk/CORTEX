-- V0034__pulse_indexes.sql: the indexes the Pulse tiles and the minutely aggregation read by
-- (spec/12_pulse_dashboard.md §6, test 1: Pulse opens in < 400 ms with 13 months of data).
-- `pulse_minutely` itself exists since V0007.
-- AI usage by time over all accounts (TOKENS_TODAY, MODELS, CACHE_HIT, the minutely job).
CREATE INDEX idx_ai_usage_at ON ai_usage(at);
-- MCP tool calls of a day (TOOLS_TOP).
CREATE INDEX idx_tool_calls_created ON tool_calls(created_at);
-- Sessions that are not resting (SESSIONS_LIVE): a handful of rows, read every few seconds.
CREATE INDEX idx_conv_live ON conversations(ended_at) WHERE resting = 0;
