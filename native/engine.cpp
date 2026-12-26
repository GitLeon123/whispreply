// Small C ABI over whisper.cpp + llama.cpp so the Rust side needs no bindgen.
#include "ggml-backend.h"
#include "llama.h"
#include "whisper.h"

#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <algorithm>
#include <atomic>
#include <cstring>
#include <string>
#include <thread>
#include <vector>

#define API extern "C"

typedef void (*wf_log_fn)(const char * text);
static wf_log_fn g_log = nullptr;

static void log_cb(ggml_log_level level, const char * text, void *) {
    if (g_log && (level == GGML_LOG_LEVEL_WARN || level == GGML_LOG_LEVEL_ERROR)) g_log(text);
}

static int n_threads() {
    // Half of the logical cores is close to the physical core count and leaves the desktop responsive.
    return std::max(2, std::min(12, (int) std::thread::hardware_concurrency() / 2));
}

static char * dup_str(const std::string & s) {
    char * p = (char *) malloc(s.size() + 1);
    memcpy(p, s.c_str(), s.size() + 1);
    return p;
}

API void wf_init(wf_log_fn log) {
    g_log = log;
    // vulkan-1.dll is delay-loaded; without a driver ggml must not touch it.
    if (!LoadLibraryExW(L"vulkan-1.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32)) _putenv_s("GGML_DISABLE_VULKAN", "1");
    whisper_log_set(log_cb, nullptr);
    llama_log_set(log_cb, nullptr);
    llama_backend_init();
}

API void wf_str_free(char * p) { free(p); }

// Name of the GPU ggml would use, or null.
API char * wf_gpu_name() {
    ggml_backend_dev_t dev = ggml_backend_dev_by_type(GGML_BACKEND_DEVICE_TYPE_GPU);
    if (!dev) dev = ggml_backend_dev_by_type(GGML_BACKEND_DEVICE_TYPE_IGPU);
    return dev ? dup_str(ggml_backend_dev_description(dev)) : nullptr;
}

// ---- speech ---------------------------------------------------------------

struct wf_whisper {
    whisper_context * ctx;
    bool gpu;
};

API char * wf_whisper_run(wf_whisper * w, const float * pcm, int n, const char * lang, const char * prompt,
                          const char * vad_model);

API wf_whisper * wf_whisper_load(const char * path, bool gpu) {
    whisper_context_params p = whisper_context_default_params();
    p.use_gpu    = gpu;
    p.flash_attn = true;
    whisper_context * ctx = whisper_init_from_file_with_params(path, p);
    if (!ctx) return nullptr;
    wf_whisper * w = new wf_whisper{ctx, gpu};
    if (gpu) {
        // Compiles the GPU pipelines now (seconds on the very first run, then cached by the driver).
        std::vector<float> quiet(WHISPER_SAMPLE_RATE);
        for (size_t i = 0; i < quiet.size(); i++) quiet[i] = (i * 7919 % 101) * 1e-5f;
        free(wf_whisper_run(w, quiet.data(), (int) quiet.size(), "en", nullptr, nullptr));
    }
    return w;
}

API void wf_whisper_free(wf_whisper * w) {
    if (!w) return;
    whisper_free(w->ctx);
    delete w;
}

API char * wf_whisper_run(wf_whisper * w, const float * pcm, int n, const char * lang, const char * prompt,
                          const char * vad_model) {
    whisper_full_params p = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
    p.n_threads        = n_threads();
    p.no_context       = true;
    p.no_timestamps    = n <= 28 * WHISPER_SAMPLE_RATE; // long audio needs timestamps to seek correctly
    p.print_progress   = false;
    p.print_realtime   = false;
    p.print_special    = false;
    p.print_timestamps = false;
    p.suppress_nst     = true;
    p.language         = lang && *lang ? lang : "auto";
    p.initial_prompt   = prompt && *prompt ? prompt : nullptr;
    p.greedy.best_of   = 1;
    if (vad_model && *vad_model) {
        p.vad                                = true;
        p.vad_model_path                     = vad_model;
        p.vad_params                         = whisper_vad_default_params();
        p.vad_params.threshold               = 0.35f;
        p.vad_params.min_silence_duration_ms = 600;
        p.vad_params.speech_pad_ms           = 200;
    }
    if (!w->gpu) {
        // The encoder always processes a 30 s window; shrinking it makes short clips usable on a CPU.
        const int need = (int) ((int64_t) n * 1500 / (30 * WHISPER_SAMPLE_RATE)) + 160;
        if (need < 1400) p.audio_ctx = std::max(512, (need + 63) / 64 * 64);
    }
    if (whisper_full(w->ctx, p, pcm, n) != 0) return nullptr;
    std::string out;
    for (int i = 0; i < whisper_full_n_segments(w->ctx); i++) out += whisper_full_get_segment_text(w->ctx, i);
    return dup_str(out);
}

// ---- text clean-up --------------------------------------------------------

struct wf_llm {
    llama_model * model;
    llama_context * ctx;
    std::vector<llama_token> cached; // tokens currently in the KV cache
};

API wf_llm * wf_llm_load(const char * path, bool gpu) {
    llama_model_params mp = llama_model_default_params();
    mp.n_gpu_layers = gpu ? 999 : 0;
    ggml_backend_dev_t cpu_only[] = {nullptr};
    if (!gpu) mp.devices = cpu_only;
    llama_model * model = llama_model_load_from_file(path, mp);
    if (!model) return nullptr;

    llama_context_params cp = llama_context_default_params();
    cp.n_ctx           = 8192;
    cp.n_batch         = 2048;
    cp.n_threads       = n_threads();
    cp.n_threads_batch = n_threads();
    cp.offload_kqv     = gpu;
    cp.op_offload      = gpu;
    llama_context * ctx = llama_init_from_model(model, cp);
    if (!ctx) {
        llama_model_free(model);
        return nullptr;
    }
    return new wf_llm{model, ctx, {}};
}

API void wf_llm_free(wf_llm * l) {
    if (!l) return;
    llama_free(l->ctx);
    llama_model_free(l->model);
    delete l;
}

// `prompt` is a fully formatted chat prompt (special tokens are parsed).
API char * wf_llm_run(wf_llm * l, const char * prompt, int max_tokens) {
    const llama_vocab * vocab = llama_model_get_vocab(l->model);
    const int len = (int) strlen(prompt);
    std::vector<llama_token> toks(len + 8);
    int n = llama_tokenize(vocab, prompt, len, toks.data(), (int) toks.size(), true, true);
    if (n <= 0 || n + max_tokens > (int) llama_n_ctx(l->ctx)) return nullptr;
    toks.resize(n);

    // The instruction prefix is identical between calls: keep it in the KV cache.
    size_t keep = 0;
    while (keep < l->cached.size() && keep + 1 < toks.size() && l->cached[keep] == toks[keep]) keep++;
    if (!llama_memory_seq_rm(llama_get_memory(l->ctx), 0, (llama_pos) keep, -1)) {
        llama_memory_clear(llama_get_memory(l->ctx), true);
        keep = 0;
    }
    l->cached.assign(toks.begin(), toks.begin() + keep);

    for (size_t i = keep; i < toks.size();) {
        const int chunk = (int) std::min<size_t>(1024, toks.size() - i);
        if (llama_decode(l->ctx, llama_batch_get_one(toks.data() + i, chunk)) != 0) {
            llama_memory_clear(llama_get_memory(l->ctx), true);
            l->cached.clear();
            return nullptr;
        }
        i += chunk;
    }
    l->cached = toks;

    llama_sampler * smpl = llama_sampler_init_greedy();
    std::string out;
    bool ok = false;
    for (int i = 0; i < max_tokens; i++) {
        llama_token t = llama_sampler_sample(smpl, l->ctx, -1);
        if (llama_vocab_is_eog(vocab, t)) { ok = true; break; }
        char buf[256];
        const int m = llama_token_to_piece(vocab, t, buf, sizeof buf, 0, false);
        if (m > 0) out.append(buf, m);
        if (llama_decode(l->ctx, llama_batch_get_one(&t, 1)) != 0) break;
        l->cached.push_back(t);
    }
    llama_sampler_free(smpl);
    return ok ? dup_str(out) : nullptr; // a truncated rewrite must never replace the dictation
}
