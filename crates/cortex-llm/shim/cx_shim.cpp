// A small C interface over llama.h for the cortex-llm helper (spec 22 §4). Compiled with llama.cpp in
// build.rs, so every struct layout comes from the real header; the Rust side sees only these functions.
//
// Nothing here writes text anywhere: llama.cpp's and ggml's log callbacks are set to a function that
// drops every message (spec 22 §7 "Logging der Bibliothek abgeschaltet").

#include "llama.h"
#include "ggml.h"

#ifdef __APPLE__
#include <malloc/malloc.h>
#endif

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <numeric>
#include <string>
#include <vector>

struct cx_engine {
    llama_model * model = nullptr;
    llama_context * ctx = nullptr;
    const llama_vocab * vocab = nullptr;
    llama_batch_ext * batch = nullptr;
    int32_t n_batch = 512;
    // what the context cache holds now (prompt and answer of the last request): a new prompt that
    // starts the same way (the static system prompt of a step) reuses it
    std::vector<llama_token> cached;
};

typedef int32_t (*cx_piece_fn)(void * user, const char * piece, int32_t len);

static void cx_drop_log(enum ggml_log_level, const char *, void *) {}

static void cx_copy(char * dst, int32_t dst_len, const char * msg) {
    if (dst == nullptr || dst_len <= 0) {
        return;
    }
    std::strncpy(dst, msg, (size_t) dst_len - 1);
    dst[dst_len - 1] = '\0';
}

extern "C" {

void cx_silence(void) {
    llama_log_set(cx_drop_log, nullptr);
    ggml_log_set(cx_drop_log, nullptr);
}

void cx_backend_init(void) {
    cx_silence();
    llama_backend_init();
}

// kv_q8: store the context cache as q8_0 (half the memory of f16; needs flash attention).
cx_engine * cx_load(const char * path, int32_t n_ctx, int32_t n_batch, int32_t n_gpu_layers, int32_t kv_q8,
                    int32_t n_threads, char * err, int32_t err_len) {
    cx_silence();
    llama_model_params mp = llama_model_default_params();
    mp.n_gpu_layers = n_gpu_layers;
    mp.load_mode = LLAMA_LOAD_MODE_MMAP;  // spec 22 §5: macOS may drop the pages under pressure, no swap
    llama_model * model = llama_model_load_from_file(path, mp);
    if (model == nullptr) {
        cx_copy(err, err_len, "the model file could not be loaded");
        return nullptr;
    }
    llama_context_params cp = llama_context_default_params();
    cp.n_ctx = (uint32_t) n_ctx;
    cp.n_batch = (uint32_t) n_batch;
    cp.n_ubatch = (uint32_t) n_batch;
    cp.n_seq_max = 1;
    if (n_threads > 0) {
        cp.n_threads = n_threads;
        cp.n_threads_batch = n_threads;
    }
    cp.no_perf = true;
    if (kv_q8) {
        cp.type_k = GGML_TYPE_Q8_0;
        cp.type_v = GGML_TYPE_Q8_0;
        cp.flash_attn_type = LLAMA_FLASH_ATTN_TYPE_ENABLED;
    }
    llama_context * ctx = llama_init_from_model(model, cp);
    if (ctx == nullptr) {
        llama_model_free(model);
        cx_copy(err, err_len, "the model context could not be created");
        return nullptr;
    }
    cx_engine * e = new cx_engine();
    e->model = model;
    e->ctx = ctx;
    e->vocab = llama_model_get_vocab(model);
    e->batch = llama_batch_ext_init(ctx);
    e->n_batch = (int32_t) llama_n_batch(ctx);
    return e;
}

void cx_free(cx_engine * e) {
    if (e == nullptr) {
        return;
    }
    if (e->batch != nullptr) {
        llama_batch_ext_free(e->batch);
    }
    if (e->ctx != nullptr) {
        llama_free(e->ctx);
    }
    if (e->model != nullptr) {
        llama_model_free(e->model);
    }
    delete e;
}

int32_t cx_n_ctx(const cx_engine * e) { return (int32_t) llama_n_ctx(e->ctx); }

uint64_t cx_model_size(const cx_engine * e) { return llama_model_size(e->model); }

uint64_t cx_model_params(const cx_engine * e) { return llama_model_n_params(e->model); }

static int32_t cx_tokenize(const cx_engine * e, const char * text, int32_t len, bool add_special, bool parse_special,
                           std::vector<llama_token> & out) {
    int32_t n = -llama_tokenize(e->vocab, text, len, nullptr, 0, add_special, parse_special);
    if (n < 0) {
        return -1;
    }
    out.resize((size_t) n);
    if (n == 0) {
        return 0;
    }
    if (llama_tokenize(e->vocab, text, len, out.data(), n, add_special, parse_special) < 0) {
        return -1;
    }
    return n;
}

// Tokens of a plain text with the model's own tokenizer (no special tokens).
int32_t cx_count(const cx_engine * e, const char * text, int32_t len) {
    std::vector<llama_token> toks;
    return cx_tokenize(e, text, len, false, false, toks);
}

// The chat of n messages through a built-in llama.cpp template (`chatml`, `mistral-v7-tekken`, …),
// ending with the start of the assistant's turn. Returns the length needed; < 0 on error.
int32_t cx_template(const char * tmpl, const char ** roles, const char ** contents, int32_t n, char * buf,
                    int32_t buf_len) {
    std::vector<llama_chat_message> msgs((size_t) n);
    for (int32_t i = 0; i < n; i++) {
        msgs[(size_t) i].role = roles[i];
        msgs[(size_t) i].content = contents[i];
    }
    return llama_chat_apply_template(tmpl, msgs.data(), (size_t) n, true, buf, buf_len);
}

// Candidates the grammar judges when the chain's own choice is not allowed (see cx_pick): the best
// 256 by logit, then the best 4,096, the whole vocabulary only when none of those passes.
static const int32_t CX_GRAMMAR_TOP = 256;
static const int32_t CX_GRAMMAR_WIDE = 4096;

// Freed heap goes back to the system at once. macOS's allocator keeps freed small blocks in its
// magazines, where `phys_footprint` (spec 20's measure) still counts them; one judgement of the whole
// vocabulary or the grammar's stacks of a long schema left 25-35 MB counted until the allocator got
// round to it (spec 22 §5: + 350 MB while working).
static void cx_give_back() {
#ifdef __APPLE__
    malloc_zone_pressure_relief(nullptr, 0);
#endif
    // Windows (D-104): the CRT heap gives pages back on its own; nothing to ask
}

static bool cx_any(const llama_token_data_array & a) {
    for (size_t i = 0; i < a.size; i++) {
        if (a.data[i].logit != -INFINITY) {
            return true;
        }
    }
    return false;
}

// The next token: the chain (greedy, or temperature and dist) chooses; the grammar is asked only
// about that choice, the way llama.cpp's own common sampler does it. Only when it refuses does the
// grammar judge candidates: first the best CX_GRAMMAR_TOP by logit, the whole vocabulary only when
// none of those is allowed. With the grammar in front of the chain, every token made it decode all
// ~250,000 vocabulary pieces into small heap vectors (llama_grammar_apply_impl): 25-53 MB of short-
// lived memory per token, which put the helper's peak over spec 22 §5's 350 MB. The token chosen is
// the same for greedy (the argmax is kept when the grammar allows it, the argmax of the allowed ones
// otherwise). `cur` and `idx` are buffers reused for the whole answer.
static llama_token cx_pick(cx_engine * e, llama_sampler * chain, llama_sampler * gram,
                           std::vector<llama_token_data> & cur, std::vector<int32_t> & idx) {
    const float * logits = llama_get_logits_ith(e->ctx, -1);
    const int32_t n_vocab = llama_vocab_n_tokens(e->vocab);
    const auto fill_all = [&]() {
        cur.resize((size_t) n_vocab);
        for (int32_t i = 0; i < n_vocab; i++) {
            cur[(size_t) i] = llama_token_data{ i, logits[i], 0.0f };
        }
        return llama_token_data_array{ cur.data(), cur.size(), -1, false };
    };
    llama_token_data_array a = fill_all();
    llama_sampler_apply(chain, &a);
    llama_token t = a.data[a.selected].id;
    if (gram == nullptr) {
        llama_sampler_accept(chain, t);
        return t;
    }
    llama_token_data one{ t, 1.0f, 0.0f };
    llama_token_data_array a1{ &one, 1, -1, false };
    llama_sampler_apply(gram, &a1);
    if (a1.data[0].logit == -INFINITY) {
        // the grammar judges candidates in slices by logit, best first: the first 256, then slices of
        // 4,096 down the vocabulary, until a slice holds an allowed token. The greedy choice is the
        // same token as judging the whole vocabulary at once (the best allowed one), but the
        // grammar's working arrays stay the size of a slice: judging all ~250,000 pieces at once
        // allocated 25-35 MB of short-lived arrays that the allocator kept counted in the footprint
        // (spec 22 §5).
        idx.resize((size_t) n_vocab);
        std::iota(idx.begin(), idx.end(), 0);
        const auto by_logit = [&](int32_t x, int32_t y) { return logits[x] > logits[y]; };
        int32_t from = 0;
        int32_t sorted = 0;
        bool found = false;
        while (from < n_vocab && !found) {
            const int32_t to = std::min(from == 0 ? CX_GRAMMAR_TOP : from + CX_GRAMMAR_WIDE, n_vocab);
            if (to > sorted) {
                std::partial_sort(idx.begin() + sorted, idx.begin() + to, idx.end(), by_logit);
                sorted = to;
            }
            cur.resize((size_t) (to - from));
            for (int32_t i = from; i < to; i++) {
                cur[(size_t) (i - from)] = llama_token_data{ idx[(size_t) i], logits[idx[(size_t) i]], 0.0f };
            }
            llama_token_data_array slice{ cur.data(), cur.size(), -1, false };
            llama_sampler_apply(gram, &slice);
            if (cx_any(slice)) {
                llama_sampler_apply(chain, &slice);
                t = slice.data[slice.selected].id;
                found = true;
            }
            from = to;
        }
        if (!found) {
            // nothing allowed anywhere: keep the chain's choice (the grammar then ends the answer)
            cx_give_back();
        }
    }
    llama_sampler_accept(gram, t);
    llama_sampler_accept(chain, t);
    return t;
}

// One completion. The context cache keeps the longest prefix it shares with the last request (the
// step's system prompt) where the model's memory allows it; else it starts empty.
// stop: 0 end of turn, 1 output limit, 2 stopped by the callback.
// Returns 0, or < 0: -1 bad prompt, -2 prompt does not fit the context, -3 decode failed, -4 grammar.
int32_t cx_generate(cx_engine * e, const char * prompt, int32_t prompt_len, const char * grammar, int32_t max_tokens,
                    float temperature, uint32_t seed, cx_piece_fn fn, void * user, int32_t * n_prompt,
                    int32_t * n_out, int32_t * stop) {
    *n_prompt = 0;
    *n_out = 0;
    *stop = 0;

    std::vector<llama_token> toks;
    if (cx_tokenize(e, prompt, prompt_len, true, true, toks) <= 0) {
        e->cached.clear();
        llama_memory_clear(llama_get_memory(e->ctx), true);
        return -1;
    }
    // the shared prefix, leaving at least one prompt token to decode (its logits start the answer)
    int32_t keep = 0;
    while (keep < (int32_t) e->cached.size() && keep + 1 < (int32_t) toks.size() &&
           e->cached[(size_t) keep] == toks[(size_t) keep]) {
        keep++;
    }
    if (keep == 0 || !llama_memory_seq_rm(llama_get_memory(e->ctx), 0, keep, -1)) {
        llama_memory_clear(llama_get_memory(e->ctx), true);
        keep = 0;
    }
    e->cached.assign(toks.begin(), toks.begin() + keep);
    const int32_t n_ctx = (int32_t) llama_n_ctx(e->ctx);
    const int32_t np = (int32_t) toks.size();
    *n_prompt = np;
    if (np + 1 >= n_ctx) {
        return -2;
    }
    if (max_tokens > n_ctx - np) {
        max_tokens = n_ctx - np;
    }

    llama_sampler * chain = llama_sampler_chain_init(llama_sampler_chain_default_params());
    // the grammar stays outside the chain: it is asked about the chain's choice (cx_pick)
    llama_sampler * gram = nullptr;
    if (grammar != nullptr && grammar[0] != '\0') {
        gram = llama_sampler_init_grammar(e->vocab, grammar, "root");
        if (gram == nullptr) {
            llama_sampler_free(chain);
            return -4;
        }
    }
    if (temperature <= 0.0f) {
        llama_sampler_chain_add(chain, llama_sampler_init_greedy());
    } else {
        llama_sampler_chain_add(chain, llama_sampler_init_temp(temperature));
        llama_sampler_chain_add(chain, llama_sampler_init_dist(seed));
    }

    // the rest of the prompt, in pieces of n_batch; logits only for its last token
    for (int32_t at = keep; at < np; at += e->n_batch) {
        const int32_t n = (np - at) < e->n_batch ? (np - at) : e->n_batch;
        llama_batch_ext_clear(e->batch);
        for (int32_t i = 0; i < n; i++) {
            const int32_t idx = llama_batch_ext_add_token(e->batch, 0, toks[(size_t) (at + i)]);
            const llama_pos pos = at + i;
            llama_batch_ext_set_pos(e->batch, idx, &pos);
        }
        if (at + n == np) {
            llama_batch_ext_set_output_logits(e->batch, n - 1, true);
        }
        if (llama_process(e->ctx, LLAMA_PROCESS_TYPE_DECODE, e->batch) != 0) {
            llama_sampler_free(chain);
            if (gram != nullptr) {
                llama_sampler_free(gram);
            }
            e->cached.clear();
            llama_memory_clear(llama_get_memory(e->ctx), true);
            return -3;
        }
        e->cached.insert(e->cached.end(), toks.begin() + at, toks.begin() + at + n);
    }

    llama_pos pos = np;
    int32_t produced = 0;
    char piece[512];
    int32_t rc = 0;
    std::vector<llama_token_data> cur;
    std::vector<int32_t> idx;
    while (true) {
        if (produced >= max_tokens) {
            *stop = 1;
            break;
        }
        const llama_token t = cx_pick(e, chain, gram, cur, idx);
        if (llama_vocab_is_eog(e->vocab, t)) {
            *stop = 0;
            break;
        }
        produced++;
        // the grammar's stacks are rebuilt for every token: what they freed goes back now and then
        if (gram != nullptr && produced % 64 == 0) {
            cx_give_back();
        }
        const int32_t n = llama_token_to_piece(e->vocab, t, piece, sizeof(piece), 0, false);
        if (n < 0) {
            rc = -3;
            break;
        }
        if (fn != nullptr && fn(user, piece, n) != 0) {
            *stop = 2;
            break;
        }
        llama_batch_ext_clear(e->batch);
        const int32_t idx = llama_batch_ext_add_token(e->batch, 0, t);
        llama_batch_ext_set_pos(e->batch, idx, &pos);
        llama_batch_ext_set_output_logits(e->batch, 0, true);
        pos++;
        if (llama_process(e->ctx, LLAMA_PROCESS_TYPE_DECODE, e->batch) != 0) {
            rc = -3;
            break;
        }
        e->cached.push_back(t);
    }
    if (rc != 0) {
        e->cached.clear();
        llama_memory_clear(llama_get_memory(e->ctx), true);
    }
    *n_out = produced;
    llama_sampler_free(chain);
    if (gram != nullptr) {
        llama_sampler_free(gram);
    }
    cx_give_back();
    return rc;
}

}  // extern "C"
