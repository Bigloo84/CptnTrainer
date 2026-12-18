// vipose.cpp — VI Emotes skeletal pose engine for CptnTrainer (GTA VI 1.0.2.1)
//
// Adapted from VI-Emotes (https://github.com/skicarver522/VI-Emotes)
// Copyright (c) 2026 VI Emotes Contributors — MIT License
// Integrated into CptnTrainer (https://github.com/CptnMathh/CptnTrainer).

#ifndef NOMINMAX
#define NOMINMAX
#endif
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif

#include <windows.h>
#include <tlhelp32.h>

#include "pose_core.hpp"

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

namespace {

using namespace vip;

// ---- game build 1.0.2.1 (verified against VI-Emotes poseplug) ----------------------------------
constexpr uint64_t kEvalPoseRva = 0x04DA5740u;
constexpr uint8_t kEvalPoseStart[] = {0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53};
// Fast/LOD pose job (runs instead of eval_pose for crowd/distant peds with skel_comp[0x71] != 0)
constexpr uint64_t kFastPoseJobRva = 0x048AB040u;
constexpr uint8_t kFastPoseJobStart[] = {0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53};
// Cloth simulation job that runs before eval_pose and reads the ped's animation frame
constexpr uint64_t kClothJobRva = 0x048B0590u;
constexpr uint8_t kClothJobStart[] = {0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53};
// crExpressions job (computes MH_* muscle helpers & RB_* roll bones from SKEL_* channels in frame)
constexpr uint64_t kExprJobRva = 0x0435EC20u;
constexpr uint8_t kExprJobStart[] = {0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC};
// ECS component type index for skeleton component (verified via enqueue_pose at 0x048AA630)
constexpr uint64_t kSkelCompIdxRva = 0x0AB7F600u;
// Official GTA VI spatial ped grid (verified via PED::GET_CLOSEST_PED at 0x04BEB910 -> 0x04F8D270)
constexpr uint64_t kPedSpatialGridPtrRva = 0x0AB72E08u;
// Global entity pool table g_EntityPools[32] (verified via PED::GET_PED_NEARBY_PEDS at 0x04BEAE36)
constexpr uint64_t kEntityPoolsRva = 0x0ABBE7C0u;

struct GameFn {
    uint64_t rva;
    uint8_t start[10];
};
constexpr GameFn kHandleToEntity{0x0526E340u, {0x56, 0x48, 0x83, 0xEC, 0x20, 0xE8, 0x86, 0x8F, 0x1C, 0xFB}};
constexpr GameFn kEntityToHandle{0x01FBBAC0u, {0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0xC5, 0xF8, 0x57}};
constexpr GameFn kPedSkeleton{0x04E258A0u, {0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE, 0xE8, 0x43}};
constexpr GameFn kBoneIndex{0x04BEA240u, {0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x85, 0xC9, 0x74}};
constexpr GameFn kParentOf{0x04DA5A50u, {0x4C, 0x8B, 0x41, 0x18, 0x8B, 0x81, 0xD0, 0x01, 0x00, 0x00}};
constexpr GameFn kEnqueuePose{0x048AA630u, {0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x20}};
constexpr GameFn kGetClosestPedBody{0x04BEB910u, {0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57}};
constexpr GameFn kQueryPedGrid{0x04F8D270u, {0x48, 0x83, 0xEC, 0x58, 0xC4, 0xE2, 0x79, 0x18, 0xC2, 0x4C}};
constexpr GameFn kGetNearbyPedsBody{0x04BEAD50u, {0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57}};

using EvalPoseFn = uintptr_t (*)(void* state, float* frame, uint8_t* records, uintptr_t defaults);
using JobFn = uint8_t (*)(void* job);
using HandleToEntityFn = void* (*)(const void* handle16);
using EntityToHandleFn = void (*)(void* entity, void* out_handle16, int type);
using PedSkeletonFn = void* (*)(void* ped);
using BoneIndexFn = int (*)(void* ped, uint32_t tag);
using ParentOfFn = int (*)(void* state, int bone);
using QueryPedGridFn = int (*)(void* grid, const float* center_vec4, float radius, void* out_entries, int max_results,
                               uint8_t flag);
using ViLogFn = void (*)(int level, const char* msg);

enum PassKind : int { kPassPose = 0, kPassCloth = 1, kPassExpr = 2, kPassFastPose = 3 };

constexpr float kBlendIn = 0.30f;
constexpr float kBlendSwitch = 0.22f;
constexpr float kBlendOut = 0.35f;
constexpr int kMaxBones = 4096;
constexpr int kSlots = 512;
constexpr double kFreeAfter = 5.0;

struct Detour6 {
    uintptr_t target = 0;
    uint8_t orig[6]{};
    uint8_t* stub = nullptr;
    bool active = false;
};

struct Active {
    std::shared_ptr<const Clip> clip_ref;
    const Clip* clip = nullptr;
    std::string clip_name;
    std::vector<int> entry_bone;
    int skel_root_bone = -1;
    void* ped = nullptr;
    void* state = nullptr;
    uint8_t handle[16]{};
    double t_start = 0;
    double t_created = 0;
    float blend_in = kBlendIn;
    std::atomic<float> rate{1.0f};
    bool rate_driven = false;
    double anim_t = 0.0;
    double last_eval_now = 0.0;
    std::atomic<double> t_stop{0};
    std::atomic<bool> finished{false};
    std::atomic<int> in_use{0};
    double retired_at = 0;

    std::mutex mtx;
    std::atomic<int> prep{0}; // 0 pending, 1 ready, -1 failed
    Skeleton skel;
    Retarget rt;
    std::vector<Q> live_lrot;
    std::vector<V3> live_lpos;
    std::vector<int> chosen_pos;
    bool live_legs_complete = false;
    std::vector<Q> rot;
    std::vector<V3> pos;
    std::vector<int> rot_index;
    std::vector<int> shared_check;
    std::vector<int> masked;
    std::vector<uint8_t> writable;
    std::vector<Q> fallback_lrot;
    std::vector<uint8_t> posed_mask;

    std::atomic<int> calls{0};
    std::atomic<int> cloth_calls{0};
    std::atomic<int> expr_calls{0};
    std::atomic<int> job_skips{0};
    std::atomic<int> written{0};
    std::atomic<int> pos_written{0};
    std::atomic<int> no_track{0};
    std::atomic<int> shared{0};
    std::atomic<bool> reported{false};
    std::string note;
};

struct Slot {
    std::atomic<Active*> cur{nullptr};
    std::atomic<Active*> prev{nullptr};
    std::mutex frame_mtx;
    const float* last_frame = nullptr;
    double last_write_time = 0.0;
    int last_ch_idx = -1;
    uint32_t last_ch_bits[4]{};
};

struct Engine {
    std::mutex api_mtx;
    std::atomic<bool> initialized{false};
    std::atomic<bool> ready{false};
    std::atomic<bool> stopping{false};
    std::atomic<int> hook_in_flight{0};

    ViLogFn log_fn = nullptr;
    uint64_t base = 0;

    Detour6 eval_hook{};
    Detour6 fast_pose_hook{};
    Detour6 cloth_hook{};
    Detour6 expr_hook{};

    EvalPoseFn original = nullptr;
    JobFn fast_pose_original = nullptr;
    JobFn cloth_original = nullptr;
    JobFn expr_original = nullptr;

    HandleToEntityFn handle_to_entity = nullptr;
    EntityToHandleFn entity_to_handle = nullptr;
    PedSkeletonFn ped_skeleton = nullptr;
    BoneIndexFn bone_index = nullptr;
    ParentOfFn parent_of = nullptr;
    QueryPedGridFn query_ped_grid = nullptr;

    bool ped_grid_ready = false;
    bool ped_pool_ready = false;
    int last_scan_total = -1;
    std::atomic<int> cloth_d2_4{0};
    std::atomic<int> cloth_sig_miss{0};
    std::atomic<int> npc_cloth_hits{0};

    Slot slots[kSlots];
    std::atomic<int> slot_hi{0};
    std::vector<Active*> retired;
    std::map<std::string, std::shared_ptr<const Clip>> clips;
    std::map<std::string, double> clip_used;
    std::vector<std::wstring> poses_dirs;
    double log_t = 0;

    std::atomic<bool> wheel_open{false};
    std::atomic<int> wheel_accum{0};
    DWORD self_pid = 0;
    DWORD wheel_tid = 0;
    HANDLE wheel_thread = nullptr;
};

Engine g;

double now_s()
{
    static LARGE_INTEGER freq = [] {
        LARGE_INTEGER f{};
        QueryPerformanceFrequency(&f);
        return f;
    }();
    LARGE_INTEGER c{};
    QueryPerformanceCounter(&c);
    return static_cast<double>(c.QuadPart) / static_cast<double>(freq.QuadPart);
}

void plog(int lvl, const char* fmt, ...)
{
    ViLogFn fn = g.log_fn;
    if (!fn)
        return;
    char line[512];
    va_list ap;
    va_start(ap, fmt);
    std::vsnprintf(line, sizeof(line), fmt, ap);
    va_end(ap);
    fn(lvl, line);
}

// ---- guarded game memory access (no C++ objects in these functions: SEH) -------------------------

bool is_valid_ptr(const void* p)
{
    const uintptr_t a = reinterpret_cast<uintptr_t>(p);
    return a >= 0x10000u && a < 0x00007FFFFFFFFFFFull;
}

bool is_valid_frame_ptr(const void* p)
{
    const uintptr_t a = reinterpret_cast<uintptr_t>(p);
    return a >= 0x10000u && a < 0x00007FFFFFFFFFFFull && (a & 0xFu) == 0;
}

uint64_t rec_holder_sig(uint64_t frame_desc_sig, uint64_t skel_data_sig)
{
    constexpr uint64_t kMul = 0x9DDFEA08EB382D69ull;
    uint64_t a = (frame_desc_sig + 0x651E95C4D06FBFB1ull) ^ skel_data_sig;
    a *= kMul;
    const uint64_t b = skel_data_sig ^ a;
    a = ((a >> 47) ^ b) * kMul;
    return ((a >> 47) ^ a) * kMul;
}

void* seh_handle_to_entity(HandleToEntityFn fn, const uint8_t handle[16])
{
    __try {
        return fn ? fn(handle) : nullptr;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return nullptr;
    }
}

void* seh_ped_skeleton(PedSkeletonFn fn, void* ped)
{
    __try {
        return (fn && is_valid_ptr(ped)) ? fn(ped) : nullptr;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return nullptr;
    }
}

int seh_bone_index(BoneIndexFn fn, void* ped, uint32_t tag)
{
    __try {
        return (fn && is_valid_ptr(ped)) ? fn(ped, tag) : -1;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return -1;
    }
}

bool seh_entity_to_handle(EntityToHandleFn fn, void* ped, uint8_t out_handle[16])
{
    __try {
        std::memset(out_handle, 0, 16);
        if (!fn || !is_valid_ptr(ped))
            return false;
        fn(ped, out_handle, 2);
        uint64_t lo = 0, hi = 0;
        std::memcpy(&lo, out_handle, 8);
        std::memcpy(&hi, out_handle + 8, 8);
        return lo != 0 || hi != 0;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

struct alignas(16) GridHit {
    const uint8_t* node;
    float dist_sq;
    uint32_t pad;
};
static_assert(sizeof(GridHit) == 16, "GridHit must be 16 bytes");

int seh_query_ped_grid(uint64_t base, QueryPedGridFn query_fn, float cx, float cy, float cz, float radius,
                       void** out_peds, float* out_d2, int max_peds)
{
    __try {
        if (!query_fn || max_peds <= 0)
            return 0;
        void* grid = *reinterpret_cast<void* const*>(base + kPedSpatialGridPtrRva);
        if (!is_valid_ptr(grid))
            return 0;
        alignas(16) float center[4] = {cx, cy, cz, 0.0f};
        alignas(16) GridHit hits[1024]{};
        int n = query_fn(grid, center, radius, hits, 1024, 0);
        if (n <= 0)
            return 0;
        if (n > 1024)
            n = 1024;
        int count = 0;
        for (int i = 0; i < n && count < max_peds; ++i) {
            const uint8_t* node = hits[i].node;
            if (!is_valid_ptr(node))
                continue;
            const uint64_t raw = *reinterpret_cast<const uint64_t*>(node - 0x20);
            void* ped = reinterpret_cast<void*>(raw & ~0xFull);
            if (!is_valid_ptr(ped))
                continue;
            out_peds[count] = ped;
            out_d2[count] = hits[i].dist_sq;
            ++count;
        }
        return count;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0;
    }
}

int seh_scan_entity_ped_pool(uint64_t base, void* player_ped, void** out_peds, int max_peds)
{
    __try {
        if (!is_valid_ptr(player_ped) || max_peds <= 0)
            return 0;
        const uint32_t player_id = *reinterpret_cast<const uint32_t*>(static_cast<const uint8_t*>(player_ped) + 0x9C);
        const uint32_t player_slot = player_id & 0x1FFFFu;
        const uint32_t pool_idx = (player_id >> 17) & 0x1Fu;
        const uint8_t* const* pools = reinterpret_cast<const uint8_t* const*>(base + kEntityPoolsRva);
        const uint8_t* pool = pools[pool_idx];
        if (!is_valid_ptr(pool))
            return 0;
        const uint8_t* storage = *reinterpret_cast<const uint8_t* const*>(pool + 0x00);
        const uint32_t elem_size = *reinterpret_cast<const uint32_t*>(pool + 0x08);
        const uint32_t cap = *reinterpret_cast<const uint32_t*>(pool + 0x0C);
        const uint32_t* flags = *reinterpret_cast<const uint32_t* const*>(pool + 0x28);
        const uint32_t alive_mask = *reinterpret_cast<const uint32_t*>(pool + 0x30);
        if (!is_valid_ptr(storage) || !is_valid_ptr(flags) || elem_size < 0x100u || elem_size > 65536u || cap == 0 ||
            cap > 4096u || player_slot >= cap)
            return 0;
        if (storage + static_cast<size_t>(player_slot) * elem_size != static_cast<const uint8_t*>(player_ped))
            return 0;
        int count = 0;
        for (uint32_t i = 0; i < cap && count < max_peds; ++i) {
            const uint32_t fl = flags[i];
            if ((fl & alive_mask) != alive_mask)
                continue;
            const uint8_t* ped = storage + static_cast<size_t>(i) * elem_size;
            const uint32_t eid = *reinterpret_cast<const uint32_t*>(ped + 0x9C);
            if ((eid & 0x1FFFFu) != i || ((eid >> 17) & 0x1Fu) != pool_idx)
                continue;
            if ((eid >> 22) != ((fl >> 17) & 0x3FFu))
                continue;
            out_peds[count++] = const_cast<uint8_t*>(ped);
        }
        return count;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0;
    }
}

bool seh_fast_pose_extract(const void* job, void** out_state, float** out_frame, uint8_t** out_records, int* out_fast_n)
{
    __try {
        const auto* j = static_cast<const uint8_t*>(job);
        if (!is_valid_ptr(j))
            return false;
        float* frame = *reinterpret_cast<float* const*>(j + 0x28);
        void* state = *reinterpret_cast<void* const*>(j + 0x30);
        uint8_t* records = *reinterpret_cast<uint8_t* const*>(j + 0x38);
        if (!is_valid_frame_ptr(frame) || !is_valid_ptr(state) || !is_valid_ptr(records))
            return false;
        const int fast_n = *reinterpret_cast<const int32_t*>(static_cast<const uint8_t*>(state) + 0x1D4);
        if (fast_n <= 0 || fast_n > kMaxBones)
            return false;
        *out_state = state;
        *out_frame = frame;
        *out_records = records;
        *out_fast_n = fast_n;
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

int seh_bone_count(const uint8_t* state)
{
    __try {
        if (!is_valid_ptr(state))
            return -1;
        const uint32_t groups = *reinterpret_cast<const uint32_t*>(state + 0x14);
        if (groups == 0 || groups > 64)
            return -1;
        int n = 0;
        for (uint32_t gi = 0; gi < groups; ++gi) {
            const uint8_t* grp = *reinterpret_cast<uint8_t* const*>(state + 0x18 + 8 * gi);
            if (!is_valid_ptr(grp))
                return -1;
            n += *reinterpret_cast<const uint16_t*>(grp + 0x6C);
        }
        return n;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return -2;
    }
}

bool seh_bone_posed_mask(const uint8_t* state, int n, uint8_t* out_mask)
{
    __try {
        if (!is_valid_ptr(state) || n <= 0)
            return false;
        const uint8_t* base = *reinterpret_cast<uint8_t* const*>(state);
        if (!is_valid_ptr(base))
            return false;
        const uint32_t posed = *reinterpret_cast<const uint32_t*>(state + 0x1D8);
        if (posed == 0 || posed > static_cast<uint32_t>(kMaxBones))
            return false;
        const auto* slots = reinterpret_cast<const int16_t*>(base + static_cast<size_t>(posed) * 0x60u + 0x30u);
        for (int b = 0; b < n; ++b)
            out_mask[b] = (slots[b] != -1) ? 1u : 0u;
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

bool seh_read_bind(const uint8_t* state, int n, float* rot4, float* pos3, int* parent, ParentOfFn parent_of)
{
    __try {
        const uint32_t groups = *reinterpret_cast<const uint32_t*>(state + 0x14);
        int b = 0;
        for (uint32_t gi = 0; gi < groups; ++gi) {
            const uint8_t* grp = *reinterpret_cast<uint8_t* const*>(state + 0x18 + 8 * gi);
            if (!is_valid_ptr(grp))
                return false;
            const int cnt = *reinterpret_cast<const uint16_t*>(grp + 0x6C);
            const uint8_t* def = *reinterpret_cast<uint8_t* const*>(grp + 0x28);
            if (cnt > 0 && !is_valid_ptr(def))
                return false;
            for (int i = 0; i < cnt && b < n; ++i, ++b) {
                const float* r = reinterpret_cast<const float*>(def + 0x50 * i);
                std::memcpy(rot4 + 4 * b, r, 16);
                std::memcpy(pos3 + 3 * b, r + 4, 12);
            }
        }
        for (int i = 0; i < n; ++i)
            parent[i] = parent_of(const_cast<uint8_t*>(state), i);
        return b == n;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

bool seh_read_records(const uint8_t* records, int n, const int* bones, int count, int which, int* out)
{
    __try {
        for (int i = 0; i < count; ++i) {
            const int b = bones[i];
            out[i] = (b >= 0 && b < n) ? *reinterpret_cast<const uint16_t*>(records + 12 * b + which) : 0xFFFF;
        }
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

bool seh_count_channel_readers(const uint8_t* records, int n, int which, const int* idx, int count, int* readers)
{
    __try {
        for (int i = 0; i < count; ++i)
            readers[i] = 0;
        for (int b = 0; b < n; ++b) {
            const int r = *reinterpret_cast<const uint16_t*>(records + 12 * b + which) & 0x7FFF;
            for (int i = 0; i < count; ++i)
                if (idx[i] == r)
                    ++readers[i];
        }
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

bool seh_read_channel(const float* frame, int idx, size_t frame_bytes, const float* bind, float* out, int n)
{
    __try {
        if (!is_valid_frame_ptr(frame) || idx < 0 || (idx & 3) != 0 || idx >= 0x7FFC)
            return false;
        if (frame_bytes > 0 && (static_cast<size_t>(idx) + 4u) * 4u > frame_bytes)
            return false;
        const float* ch = frame + idx;
        uint32_t bits[4];
        std::memcpy(bits, ch, 16);
        const bool use_default = (bits[0] & bits[1] & bits[2] & bits[3]) == 0xFFFFFFFFu;
        const float* src = use_default ? bind : ch;
        for (int k = 0; k < n; ++k)
            out[k] = src[k];
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

bool seh_job_extract(const void* job, uint64_t base, PassKind pass, void** out_state, float** out_frame,
                     uint8_t** out_records, int* out_rec_count, size_t* out_frame_bytes,
                     bool* out_d2_4, bool* out_sig_miss)
{
    __try {
        if (out_d2_4)
            *out_d2_4 = false;
        if (out_sig_miss)
            *out_sig_miss = false;
        const auto* j = static_cast<const uint8_t*>(job);
        if (!is_valid_ptr(j))
            return false;
        float* frame = *reinterpret_cast<float* const*>(j + 0x28);
        if (!is_valid_frame_ptr(frame))
            return false;
        const size_t owner_off = (pass == kPassCloth) ? 0x38u : 0x30u;
        const uint8_t* owner = *reinterpret_cast<const uint8_t* const*>(j + owner_off);
        if (!is_valid_ptr(owner))
            return false;
        const uint8_t* frame_desc = nullptr;
        size_t frame_bytes = 0;
        if (pass == kPassCloth) {
            if (out_d2_4 && owner[0xD2] == 4u)
                *out_d2_4 = true;
            frame_desc = *reinterpret_cast<const uint8_t* const*>(j + 0x30);
            if (!is_valid_ptr(frame_desc))
                return false;
            frame_bytes = *reinterpret_cast<const uint32_t*>(frame_desc + 0x34);
        } else {
            frame_desc = owner + 8;
            frame_bytes = *reinterpret_cast<const uint16_t*>(frame_desc + 0x34);
        }
        if (frame_bytes < 16u || frame_bytes > 0x100000u)
            return false;
        const uint8_t* comp_container = *reinterpret_cast<const uint8_t* const*>(owner + 0x98);
        if (!is_valid_ptr(comp_container))
            return false;
        const uint8_t skel_comp_id = *reinterpret_cast<const uint8_t*>(base + kSkelCompIdxRva);
        const uint8_t slot_idx = comp_container[0xC0 + skel_comp_id];
        if (slot_idx == 0xFFu)
            return false;
        const uint8_t* skel_comp =
            *reinterpret_cast<const uint8_t* const*>(comp_container + 0x10 + static_cast<size_t>(slot_idx) * 8);
        if (!is_valid_ptr(skel_comp))
            return false;
        void* state = *reinterpret_cast<void* const*>(skel_comp + 0x60);
        if (!is_valid_ptr(state))
            return false;
        *out_state = state;
        const uint8_t* rec_holder = *reinterpret_cast<const uint8_t* const*>(owner + 0x88);
        if (!is_valid_ptr(rec_holder))
            return false;
        const uint64_t f_sig = *reinterpret_cast<const uint64_t*>(frame_desc + 0x28);
        const uint64_t s_sig = *reinterpret_cast<const uint64_t*>(static_cast<const uint8_t*>(state) + 0x1B8);
        const uint64_t expected = rec_holder_sig(f_sig, s_sig);
        if (*reinterpret_cast<const uint64_t*>(rec_holder) != expected) {
            if (out_sig_miss)
                *out_sig_miss = true;
            return false;
        }
        const uint32_t rec_bytes = *reinterpret_cast<const uint32_t*>(rec_holder + 0x18);
        const int rec_count = static_cast<int>(rec_bytes / 12u);
        if (rec_count <= 0 || rec_count > kMaxBones)
            return false;
        *out_frame = frame;
        *out_records = const_cast<uint8_t*>(rec_holder + 0x20);
        *out_rec_count = rec_count;
        *out_frame_bytes = frame_bytes;
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

bool seh_read_raw16(const float* frame, int idx, size_t frame_bytes, uint32_t out[4])
{
    __try {
        if (!is_valid_frame_ptr(frame) || idx < 0 || (idx & 3) != 0 || idx >= 0x7FFC)
            return false;
        if (frame_bytes > 0 && (static_cast<size_t>(idx) + 4u) * 4u > frame_bytes)
            return false;
        std::memcpy(out, frame + idx, 16);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

bool seh_blend_channel(float* frame, int idx, size_t frame_bytes, const float* bind, const float* ours, float w, int n,
                       uint32_t* out_written_bits = nullptr)
{
    __try {
        if (!is_valid_frame_ptr(frame) || idx < 0 || (idx & 3) != 0 || idx >= 0x7FFC)
            return false;
        if (frame_bytes > 0 && (static_cast<size_t>(idx) + 4u) * 4u > frame_bytes)
            return false;
        float* ch = frame + idx;
        uint32_t bits[4];
        std::memcpy(bits, ch, 16);
        const bool use_default = (bits[0] & bits[1] & bits[2] & bits[3]) == 0xFFFFFFFFu;
        float orig[4];
        std::memcpy(orig, use_default ? bind : ch, 16);
        if (n == 4) {
            const Q q = slerp(Q{orig[0], orig[1], orig[2], orig[3]}, Q{ours[0], ours[1], ours[2], ours[3]}, w);
            ch[0] = q.x;
            ch[1] = q.y;
            ch[2] = q.z;
            ch[3] = q.w;
        } else {
            for (int k = 0; k < 3; ++k)
                ch[k] = orig[k] + (ours[k] - orig[k]) * w;
            if (use_default)
                ch[3] = 0.0f;
        }
        if (out_written_bits)
            std::memcpy(out_written_bits, ch, 16);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

// ---- pose thread ---------------------------------------------------------------------------------

bool prepare(Active& a, const float* frame, const uint8_t* records, int fast_n)
{
    const auto* st = static_cast<const uint8_t*>(a.state);
    const int n = seh_bone_count(st);
    if (n <= 0 || n > kMaxBones) {
        a.note = "could not read skeleton (bone count " + std::to_string(n) + ")";
        return false;
    }
    std::vector<float> rot(4 * n), pos(3 * n);
    std::vector<int> parent(n);
    if (!seh_read_bind(st, n, rot.data(), pos.data(), parent.data(), g.parent_of)) {
        a.note = "could not read bind pose";
        return false;
    }
    a.skel.parent = parent;
    a.skel.bind_rot.resize(n);
    a.skel.bind_pos.resize(n);
    for (int b = 0; b < n; ++b) {
        a.skel.bind_rot[b] = {rot[4 * b], rot[4 * b + 1], rot[4 * b + 2], rot[4 * b + 3]};
        a.skel.bind_pos[b] = {pos[3 * b], pos[3 * b + 1], pos[3 * b + 2]};
        if (parent[b] >= b) {
            a.note = "bone " + std::to_string(b) + " comes before parent " + std::to_string(parent[b]);
            return false;
        }
    }
    a.skel.entry_bone = a.entry_bone;
    for (int& b : a.skel.entry_bone)
        if (b >= n)
            b = -1;
    if (!a.rt.prepare(*a.clip, a.skel)) {
        a.note = a.rt.note;
        return false;
    }

    auto has_dedicated_pos = [&](int b) -> bool {
        if (b < 0 || b >= n || !records)
            return false;
        int pidx = 0;
        if (!seh_read_records(records, n, &b, 1, 0, &pidx) || (pidx & 0x8000))
            return false;
        const int masked = pidx & 0x7FFF;
        int readers = 0;
        return seh_count_channel_readers(records, n, 0, &masked, 1, &readers) && readers == 1;
    };
    auto is_common_ancestor = [&](int cand) -> bool {
        if (cand < 0 || cand >= n)
            return false;
        for (int ob : a.rt.offset_bones)
            if (ob != cand && !a.rt.is_ancestor(a.skel, cand, ob))
                return false;
        return true;
    };

    std::vector<int> chosen_pos;
    if (a.skel_root_bone >= 0 && is_common_ancestor(a.skel_root_bone) && has_dedicated_pos(a.skel_root_bone)) {
        chosen_pos.push_back(a.skel_root_bone);
    } else {
        for (int anc = a.rt.root_bone; anc >= 0; anc = a.skel.parent[anc]) {
            if (is_common_ancestor(anc) && has_dedicated_pos(anc)) {
                chosen_pos.push_back(anc);
                break;
            }
        }
    }
    if (chosen_pos.empty()) {
        for (int ob : a.rt.offset_bones)
            if (has_dedicated_pos(ob))
                chosen_pos.push_back(ob);
    }

    std::vector<Q> live_lrot = a.skel.bind_rot;
    std::vector<V3> live_lpos = a.skel.bind_pos;
    std::vector<uint8_t> got_rot(n, 0);
    if (is_valid_frame_ptr(frame) && is_valid_ptr(records)) {
        std::vector<uint8_t> pm(n, 1);
        if (fast_n > 0) {
            for (int b = 0; b < n; ++b)
                pm[b] = (b < fast_n) ? 1u : 0u;
        } else {
            seh_bone_posed_mask(st, n, pm.data());
        }
        const int rec_lim = (fast_n > 0 && fast_n < n) ? fast_n : n;
        std::vector<int> to_read = a.rt.body_chain;
        for (int b : chosen_pos)
            to_read.push_back(b);
        for (int b : to_read) {
            if (b < 0 || b >= rec_lim || !pm[b])
                continue;
            int ridx = 0, pidx = 0;
            if (seh_read_records(records, rec_lim, &b, 1, 2, &ridx) && !(ridx & 0x8000)) {
                const Q& bq = a.skel.bind_rot[b];
                const float bind[4] = {bq.x, bq.y, bq.z, bq.w};
                float out[4]{};
                if (seh_read_channel(frame, ridx & 0x7FFF, 0, bind, out, 4)) {
                    live_lrot[b] = qnorm(Q{out[0], out[1], out[2], out[3]});
                    got_rot[b] = 1u;
                }
            }
            if (seh_read_records(records, rec_lim, &b, 1, 0, &pidx) && !(pidx & 0x8000)) {
                const V3& bp = a.skel.bind_pos[b];
                const float bind[4] = {bp.x, bp.y, bp.z, 0.0f};
                float out[3]{};
                if (seh_read_channel(frame, pidx & 0x7FFF, 0, bind, out, 3))
                    live_lpos[b] = {out[0], out[1], out[2]};
            }
        }
    }
    bool legs_complete = true;
    for (int idx_leg : {0, 1, 2, 4, 5, 6}) {
        const int lb = a.rt.leg_bones[idx_leg];
        if (lb >= 0 && lb < n && !got_rot[lb])
            legs_complete = false;
    }
    a.live_lrot = std::move(live_lrot);
    a.live_lpos = std::move(live_lpos);
    a.chosen_pos = std::move(chosen_pos);
    a.live_legs_complete = legs_complete;
    a.rt.configure_grounding(*a.clip, a.skel, a.chosen_pos, a.live_lrot, a.live_lpos, a.live_legs_complete);

    char buf[512];
    std::snprintf(buf, sizeof(buf),
                  "%s: skel %d, %d clip bones, %zu write, pos %d (live=%d, lbasis=%d, leg=%.2fm, scale=%.2f, bias=%+.3fm)",
                  a.clip_name.c_str(), n, a.rt.mapped, a.rt.write.size(),
                  a.chosen_pos.empty() ? -1 : a.chosen_pos[0], a.rt.used_live_idle ? 1 : 0,
                  a.rt.used_live_basis ? 1 : 0, a.rt.leg_length, a.rt.scale, a.rt.ground_bias);
    a.note = buf;
    return true;
}

bool prepare_from_cached(Active& a, const Active& old)
{
    const int n = static_cast<int>(old.skel.parent.size());
    if (n <= 0 || n > kMaxBones || old.live_lrot.size() != static_cast<size_t>(n) ||
        old.live_lpos.size() != static_cast<size_t>(n))
        return false;
    a.skel.parent = old.skel.parent;
    a.skel.bind_rot = old.skel.bind_rot;
    a.skel.bind_pos = old.skel.bind_pos;
    a.skel.entry_bone = a.entry_bone;
    for (int& b : a.skel.entry_bone)
        if (b >= n)
            b = -1;
    if (!a.rt.prepare(*a.clip, a.skel)) {
        a.note = a.rt.note;
        return false;
    }
    a.live_lrot = old.live_lrot;
    a.live_lpos = old.live_lpos;
    a.chosen_pos = old.chosen_pos;
    a.live_legs_complete = old.live_legs_complete;
    a.rt.configure_grounding(*a.clip, a.skel, a.chosen_pos, a.live_lrot, a.live_lpos, a.live_legs_complete);

    char buf[512];
    std::snprintf(buf, sizeof(buf),
                  "%s: skel %d, %d clip bones, %zu write, pos %d (cached, leg=%.2fm, scale=%.2f)",
                  a.clip_name.c_str(), n, a.rt.mapped, a.rt.write.size(),
                  a.chosen_pos.empty() ? -1 : a.chosen_pos[0], a.rt.leg_length, a.rt.scale);
    a.note = buf;
    return true;
}

void prepare_guarded(Active* a, void* state, const float* frame, const uint8_t* records, int fast_n)
{
    if (!a || a->state != state || a->prep.load(std::memory_order_acquire) != 0)
        return;
    a->in_use.fetch_add(1, std::memory_order_acq_rel);
    {
        std::unique_lock<std::mutex> lock(a->mtx);
        if (a->prep.load(std::memory_order_relaxed) == 0)
            a->prep.store(prepare(*a, frame, records, fast_n) ? 1 : -1, std::memory_order_release);
    }
    a->in_use.fetch_sub(1, std::memory_order_acq_rel);
}

float compute_weight(const Active& a, double now)
{
    const float elapsed = static_cast<float>(now - a.t_created);
    float w = std::fmin(1.0f, std::fmax(0.0f, elapsed) / a.blend_in);
    const double ts = a.t_stop.load(std::memory_order_acquire);
    if (ts > 0)
        w *= std::fmin(1.0f, std::fmax(0.0f, 1.0f - static_cast<float>(now - ts) / kBlendOut));
    return w;
}

void bump_pass_counter(Active& a, PassKind pass)
{
    if (pass == kPassCloth)
        a.cloth_calls.fetch_add(1, std::memory_order_relaxed);
    else if (pass == kPassExpr)
        a.expr_calls.fetch_add(1, std::memory_order_relaxed);
    else
        a.calls.fetch_add(1, std::memory_order_relaxed);
}

void apply(Active& a, float* frame, uint8_t* records, int rec_count, size_t frame_bytes, PassKind pass, double now,
           int* out_marker_idx, uint32_t out_marker_bits[4])
{
    std::unique_lock<std::mutex> lock(a.mtx);
    if ((pass == kPassPose || pass == kPassFastPose) && a.prep.load(std::memory_order_relaxed) == 0)
        a.prep.store(prepare(a, frame, records, pass == kPassFastPose ? rec_count : 0) ? 1 : -1, std::memory_order_release);
    if (a.prep.load(std::memory_order_relaxed) != 1)
        return;
    if (!is_valid_frame_ptr(frame) || !is_valid_ptr(records))
        return;

    const auto* st = static_cast<const uint8_t*>(a.state);
    const int n = static_cast<int>(a.skel.parent.size());
    if (seh_bone_count(st) != n)
        return;
    const int rec_n = (rec_count > 0 && rec_count < n) ? rec_count : n;
    a.posed_mask.assign(n, 0);
    if (pass == kPassFastPose) {
        for (int b = 0; b < rec_n; ++b)
            a.posed_mask[b] = 1u;
    } else if (!seh_bone_posed_mask(st, n, a.posed_mask.data())) {
        return;
    }

    const float w = compute_weight(a, now);
    const double ts = a.t_stop.load(std::memory_order_acquire);
    if (ts > 0 && w <= 0.0f) {
        a.finished.store(true, std::memory_order_release);
        return;
    }
    const float cur_rate = a.rate.load(std::memory_order_relaxed);
    if (!a.rate_driven && std::fabs(cur_rate - 1.0f) < 1e-4f) {
        a.anim_t = std::fmax(0.0, now - a.t_start);
        a.last_eval_now = now;
    } else {
        if (!a.rate_driven) {
            a.rate_driven = true;
            a.anim_t = std::fmax(0.0, now - a.t_start);
            a.last_eval_now = now;
        }
        double dt = now - a.last_eval_now;
        if (dt > 0.0) {
            if (dt > 0.1)
                dt = 0.1;
            a.anim_t += dt * static_cast<double>(cur_rate);
            a.last_eval_now = now;
        }
    }
    const int count = static_cast<int>(a.rt.write.size());
    std::vector<int>& idx = a.rot_index;
    idx.resize(count);
    if (!seh_read_records(records, rec_n, a.rt.write.data(), count, 2, idx.data()))
        return;
    std::vector<int>& readers = a.shared_check;
    readers.resize(count);
    a.masked.resize(count);
    for (int i = 0; i < count; ++i)
        a.masked[i] = idx[i] & 0x7FFF;
    if (!seh_count_channel_readers(records, rec_n, 2, a.masked.data(), count, readers.data()))
        return;

    Q live_root_rot = a.skel.bind_rot[0];
    if (rec_n > 0 && a.posed_mask[0]) {
        int r0 = 0;
        const int b0 = 0;
        if (seh_read_records(records, rec_n, &b0, 1, 2, &r0) && !(r0 & 0x8000)) {
            const Q& bq = a.skel.bind_rot[0];
            const float bind[4] = {bq.x, bq.y, bq.z, bq.w};
            float out[4]{};
            if (seh_read_channel(frame, r0 & 0x7FFF, frame_bytes, bind, out, 4))
                live_root_rot = qnorm(Q{out[0], out[1], out[2], out[3]});
        }
    }

    a.writable.resize(count);
    a.fallback_lrot.resize(count);
    int no_track = 0, shared = 0;
    for (int i = 0; i < count; ++i) {
        const int b = a.rt.write[i];
        const bool has_track = !(idx[i] & 0x8000);
        const bool is_shared = has_track && readers[i] > 1;
        const bool ok_w = has_track && !is_shared && b >= 0 && b < rec_n && a.posed_mask[b];
        a.writable[i] = ok_w ? 1u : 0u;
        if (!has_track)
            ++no_track;
        else if (is_shared)
            ++shared;
        if (!ok_w) {
            Q actual = (b >= 0 && b < n) ? a.skel.bind_rot[b] : Q{};
            if (has_track && b >= 0 && b < rec_n && a.posed_mask[b]) {
                const float bind[4] = {actual.x, actual.y, actual.z, actual.w};
                float out[4]{};
                if (seh_read_channel(frame, a.masked[i], frame_bytes, bind, out, 4))
                    actual = qnorm(Q{out[0], out[1], out[2], out[3]});
            }
            a.fallback_lrot[i] = actual;
        }
    }

    a.rt.evaluate(*a.clip, a.skel, static_cast<float>(std::fmax(0.0, a.anim_t)), a.rot, a.pos,
                  &live_root_rot, a.writable.data(), a.fallback_lrot.data());

    int written = 0;
    for (int i = 0; i < count; ++i) {
        if (!a.writable[i])
            continue;
        const int b = a.rt.write[i];
        const Q& bq = a.skel.bind_rot[b];
        const float bind[4] = {bq.x, bq.y, bq.z, bq.w};
        const float ours[4] = {a.rot[i].x, a.rot[i].y, a.rot[i].z, a.rot[i].w};
        uint32_t wbits[4]{};
        if (seh_blend_channel(frame, a.masked[i], frame_bytes, bind, ours, w, 4, wbits)) {
            if (written == 0 && out_marker_idx && out_marker_bits) {
                *out_marker_idx = a.masked[i];
                std::memcpy(out_marker_bits, wbits, 16);
            }
            ++written;
        }
    }
    int pos_written = 0;
    for (size_t k = 0; k < a.rt.pos_bones.size() && k < a.pos.size(); ++k) {
        int pidx = 0;
        const int pb = a.rt.pos_bones[k];
        if (pb < 0 || pb >= rec_n || !a.posed_mask[pb])
            continue;
        if (seh_read_records(records, rec_n, &pb, 1, 0, &pidx) && !(pidx & 0x8000)) {
            const int pmasked = pidx & 0x7FFF;
            int preaders = 0;
            if (seh_count_channel_readers(records, rec_n, 0, &pmasked, 1, &preaders) && preaders <= 1) {
                const V3& bp = a.skel.bind_pos[pb];
                const float bind[4] = {bp.x, bp.y, bp.z, 0};
                const float ours[4] = {a.pos[k].x, a.pos[k].y, a.pos[k].z, 0};
                if (seh_blend_channel(frame, pmasked, frame_bytes, bind, ours, w, 3))
                    ++pos_written;
            }
        }
    }
    bump_pass_counter(a, pass);
    if (written > 0 || pass == kPassPose || pass == kPassFastPose) {
        a.written.store(written, std::memory_order_relaxed);
        a.pos_written.store(pos_written, std::memory_order_relaxed);
        a.no_track.store(no_track, std::memory_order_relaxed);
        a.shared.store(shared, std::memory_order_relaxed);
    }
}

void apply_guarded(Active* a, void* state, float* frame, uint8_t* records, int rec_count, size_t frame_bytes,
                   PassKind pass, double now, int* out_marker_idx, uint32_t out_marker_bits[4])
{
    if (!a || a->state != state || a->finished.load(std::memory_order_acquire))
        return;
    if (pass != kPassPose && pass != kPassFastPose && a->prep.load(std::memory_order_acquire) != 1)
        return;
    a->in_use.fetch_add(1, std::memory_order_acq_rel);
    apply(*a, frame, records, rec_count, frame_bytes, pass, now, out_marker_idx, out_marker_bits);
    a->in_use.fetch_sub(1, std::memory_order_acq_rel);
}

void apply_slot(Slot& sl, int slot_idx, void* state, float* frame, uint8_t* records, int rec_count, size_t frame_bytes,
                PassKind pass)
{
    Active* cur = sl.cur.load(std::memory_order_acquire);
    if (!cur || cur->state != state)
        return;
    if (pass == kPassCloth && slot_idx > 0)
        g.npc_cloth_hits.fetch_add(1, std::memory_order_relaxed);
    if ((pass == kPassPose || pass == kPassFastPose) && cur->prep.load(std::memory_order_acquire) == 0)
        prepare_guarded(cur, state, frame, records, pass == kPassFastPose ? rec_count : 0);

    std::unique_lock<std::mutex> slot_lock(sl.frame_mtx);
    cur = sl.cur.load(std::memory_order_acquire);
    if (!cur || cur->state != state)
        return;

    const double now = now_s();
    const bool cur_ready = cur->prep.load(std::memory_order_acquire) == 1;
    const float w_cur = cur_ready ? compute_weight(*cur, now) : 0.0f;
    const bool allow_dedup = (pass == kPassCloth) || !cur_ready || (w_cur < 0.999f);
    if (allow_dedup && sl.last_frame == frame && sl.last_ch_idx >= 0 && (now - sl.last_write_time) < 0.015) {
        uint32_t cur_bits[4]{};
        if (seh_read_raw16(frame, sl.last_ch_idx, frame_bytes, cur_bits) &&
            std::memcmp(cur_bits, sl.last_ch_bits, 16) == 0) {
            bump_pass_counter(*cur, pass);
            if (pass == kPassPose || pass == kPassFastPose)
                sl.last_frame = nullptr;
            return;
        }
    }

    Active* prev = sl.prev.load(std::memory_order_acquire);
    int marker_idx = -1;
    uint32_t marker_bits[4]{};
    if (cur_ready) {
        if (prev && prev->state == state && !prev->finished.load(std::memory_order_acquire) && w_cur < 0.999f)
            apply_guarded(prev, state, frame, records, rec_count, frame_bytes, pass, now, &marker_idx, marker_bits);
        apply_guarded(cur, state, frame, records, rec_count, frame_bytes, pass, now, &marker_idx, marker_bits);
    } else if (prev && prev->state == state && !prev->finished.load(std::memory_order_acquire) &&
               prev->prep.load(std::memory_order_acquire) == 1) {
        apply_guarded(prev, state, frame, records, rec_count, frame_bytes, pass, now, &marker_idx, marker_bits);
    } else {
        cur->job_skips.fetch_add(1, std::memory_order_relaxed);
    }

    if (pass == kPassPose || pass == kPassFastPose) {
        sl.last_frame = nullptr;
    } else if (marker_idx >= 0) {
        sl.last_frame = frame;
        sl.last_write_time = now;
        sl.last_ch_idx = marker_idx;
        std::memcpy(sl.last_ch_bits, marker_bits, 16);
    }
}

void apply_job_frame(void* job, PassKind pass)
{
    const int hi = g.slot_hi.load(std::memory_order_acquire);
    if (hi <= 0)
        return;
    void* state = nullptr;
    float* frame = nullptr;
    uint8_t* records = nullptr;
    int rec_count = 0;
    size_t frame_bytes = 0;
    bool d2_4 = false;
    bool sig_miss = false;
    const bool ok = seh_job_extract(job, g.base, pass, &state, &frame, &records, &rec_count, &frame_bytes,
                                    &d2_4, &sig_miss);
    if (!state)
        return;
    for (int i = 0; i < hi; ++i) {
        Slot& sl = g.slots[i];
        Active* cur = sl.cur.load(std::memory_order_acquire);
        if (!cur || cur->state != state)
            continue;
        if (pass == kPassCloth) {
            if (d2_4)
                g.cloth_d2_4.fetch_add(1, std::memory_order_relaxed);
            if (sig_miss)
                g.cloth_sig_miss.fetch_add(1, std::memory_order_relaxed);
        }
        if (ok)
            apply_slot(sl, i, state, frame, records, rec_count, frame_bytes, pass);
        break;
    }
}

uintptr_t on_eval_pose(void* state, float* frame, uint8_t* records, uintptr_t defaults)
{
    if (!g.stopping.load(std::memory_order_acquire)) {
        g.hook_in_flight.fetch_add(1, std::memory_order_acq_rel);
        const int hi = g.slot_hi.load(std::memory_order_acquire);
        if (hi > 0 && is_valid_frame_ptr(frame) && is_valid_ptr(records)) {
            for (int i = 0; i < hi; ++i) {
                Slot& sl = g.slots[i];
                Active* cur = sl.cur.load(std::memory_order_acquire);
                if (!cur || cur->state != state)
                    continue;
                apply_slot(sl, i, state, frame, records, 0, 0, kPassPose);
                break;
            }
        }
        g.hook_in_flight.fetch_sub(1, std::memory_order_acq_rel);
    }
    return g.original(state, frame, records, defaults);
}

uint8_t on_fast_pose_job(void* job)
{
    if (!g.stopping.load(std::memory_order_acquire)) {
        g.hook_in_flight.fetch_add(1, std::memory_order_acq_rel);
        const int hi = g.slot_hi.load(std::memory_order_acquire);
        if (hi > 0) {
            void* state = nullptr;
            float* frame = nullptr;
            uint8_t* records = nullptr;
            int fast_n = 0;
            if (seh_fast_pose_extract(job, &state, &frame, &records, &fast_n)) {
                for (int i = 0; i < hi; ++i) {
                    Slot& sl = g.slots[i];
                    Active* cur = sl.cur.load(std::memory_order_acquire);
                    if (!cur || cur->state != state)
                        continue;
                    apply_slot(sl, i, state, frame, records, fast_n, 0, kPassFastPose);
                    break;
                }
            }
        }
        g.hook_in_flight.fetch_sub(1, std::memory_order_acq_rel);
    }
    return g.fast_pose_original(job);
}

uint8_t on_cloth_job(void* job)
{
    if (!g.stopping.load(std::memory_order_acquire)) {
        g.hook_in_flight.fetch_add(1, std::memory_order_acq_rel);
        apply_job_frame(job, kPassCloth);
        g.hook_in_flight.fetch_sub(1, std::memory_order_acq_rel);
    }
    return g.cloth_original(job);
}

uint8_t on_expr_job(void* job)
{
    if (!g.stopping.load(std::memory_order_acquire)) {
        g.hook_in_flight.fetch_add(1, std::memory_order_acq_rel);
        apply_job_frame(job, kPassExpr);
        g.hook_in_flight.fetch_sub(1, std::memory_order_acq_rel);
    }
    return g.expr_original(job);
}

// ---- mouse wheel hook (active only while the emote wheel is open) ------------------------------

LRESULT CALLBACK low_level_mouse_proc(int code, WPARAM wParam, LPARAM lParam)
{
    if (code >= 0 && wParam == WM_MOUSEWHEEL && g.wheel_open.load(std::memory_order_relaxed)) {
        DWORD fg_pid = 0;
        const HWND fg = GetForegroundWindow();
        if (fg)
            GetWindowThreadProcessId(fg, &fg_pid);
        if (fg_pid == g.self_pid) {
            const auto* ms = reinterpret_cast<const MSLLHOOKSTRUCT*>(lParam);
            const int16_t delta = static_cast<int16_t>(HIWORD(ms->mouseData));
            if (delta != 0) {
                g.wheel_accum.fetch_add(delta, std::memory_order_acq_rel);
                return 1; // consume so scrolling emote pages does not switch weapons
            }
        }
    }
    return CallNextHookEx(nullptr, code, wParam, lParam);
}

DWORD WINAPI wheel_thread_proc(LPVOID)
{
    const HHOOK hhk = SetWindowsHookExW(WH_MOUSE_LL, &low_level_mouse_proc, nullptr, 0);
    if (!hhk)
        return 0;
    MSG msg{};
    while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    UnhookWindowsHookEx(hhk);
    return 0;
}

// ---- slot & clip management ----------------------------------------------------------------------

void retire(Active* a)
{
    if (!a)
        return;
    a->retired_at = now_s();
    g.retired.push_back(a);
}

void retire_slot(Slot& sl)
{
    {
        std::unique_lock<std::mutex> lock(sl.frame_mtx);
        sl.last_frame = nullptr;
        sl.last_ch_idx = -1;
    }
    retire(sl.prev.exchange(nullptr, std::memory_order_acq_rel));
    retire(sl.cur.exchange(nullptr, std::memory_order_acq_rel));
}

void free_retired()
{
    const double now = now_s();
    for (size_t i = 0; i < g.retired.size();) {
        Active* a = g.retired[i];
        if (now - a->retired_at > kFreeAfter && a->in_use.load(std::memory_order_acquire) == 0) {
            delete a;
            g.retired[i] = g.retired.back();
            g.retired.pop_back();
        } else {
            ++i;
        }
    }
    for (auto it = g.clips.begin(); it != g.clips.end();) {
        if (g.clips.size() > 6 && now - g.clip_used[it->first] > 60.0) {
            g.clip_used.erase(it->first);
            it = g.clips.erase(it);
        } else {
            ++it;
        }
    }
}

std::shared_ptr<const Clip> load_clip_exact(const std::string& name, std::string& err)
{
    if (auto it = g.clips.find(name); it != g.clips.end())
        return it->second;
    auto c = std::make_shared<Clip>();
    for (const std::wstring& dir : g.poses_dirs) {
        if (dir.empty())
            continue;
        std::wstring path = dir;
        if (path.back() != L'\\' && path.back() != L'/')
            path.push_back(L'\\');
        path.append(name.begin(), name.end());
        path.append(L".vian");
        err.clear();
        if (c->load(path.c_str(), err)) {
            g.clips[name] = c;
            return c;
        }
        if (err != "file not found")
            return nullptr;
        *c = Clip{};
    }
    return nullptr;
}

std::shared_ptr<const Clip> get_clip(const std::string& name, std::string& err)
{
    g.clip_used[name] = now_s();
    if (auto c = load_clip_exact(name, err))
        return c;
    if (name.size() > 5 && name.compare(name.size() - 5, 5, "_move") == 0) {
        std::string base = name.substr(0, name.size() - 5);
        g.clip_used[base] = now_s();
        return load_clip_exact(base, err);
    }
    return nullptr;
}

Slot* slot_of(const uint8_t handle[16])
{
    for (Slot& sl : g.slots) {
        Active* a = sl.cur.load(std::memory_order_acquire);
        if (a && std::memcmp(a->handle, handle, 16) == 0)
            return &sl;
    }
    return nullptr;
}

void stop_slot(Slot& sl)
{
    Active* a = sl.cur.load(std::memory_order_acquire);
    if (a && a->t_stop.load(std::memory_order_acquire) == 0)
        a->t_stop.store(now_s(), std::memory_order_release);
}

void tick_slot(Slot& sl, int index, bool& logged)
{
    Active* prev = sl.prev.load(std::memory_order_acquire);
    if (prev && (prev->finished.load(std::memory_order_acquire) ||
                 (prev->t_stop.load(std::memory_order_acquire) > 0 && now_s() - prev->t_stop.load(std::memory_order_acquire) > 2.0)))
        retire(sl.prev.exchange(nullptr, std::memory_order_acq_rel));

    Active* a = sl.cur.load(std::memory_order_acquire);
    if (!a)
        return;
    if (a->finished.load(std::memory_order_acquire) ||
        (a->t_stop.load(std::memory_order_acquire) > 0 && now_s() - a->t_stop.load(std::memory_order_acquire) > 2.0)) {
        retire_slot(sl);
        if (index == 0)
            plog(0, "vipose: stopped");
        return;
    }

    void* ped = seh_handle_to_entity(g.handle_to_entity, a->handle);
    void* st = ped ? seh_ped_skeleton(g.ped_skeleton, ped) : nullptr;
    if (st != a->state) {
        if (index == 0)
            plog(0, "vipose: ped skeleton changed, stopping");
        retire_slot(sl);
        return;
    }

    const int prep_val = a->prep.load(std::memory_order_acquire);
    const double age = now_s() - a->t_created;
    if (!a->reported.load(std::memory_order_relaxed) &&
        (a->calls.load(std::memory_order_relaxed) > 0 || a->cloth_calls.load(std::memory_order_relaxed) > 0 ||
         a->expr_calls.load(std::memory_order_relaxed) > 0 || age > 1.5)) {
        std::unique_lock<std::mutex> lock(a->mtx, std::try_to_lock);
        if (lock.owns_lock() && a->prep.load(std::memory_order_relaxed) != 0) {
            const int pv = a->prep.load(std::memory_order_relaxed);
            a->reported.store(true, std::memory_order_relaxed);
            if (index == 0 || pv != 1)
                plog(pv == 1 ? 0 : 1, "vipose: slot %d: %s", index, a->note.c_str());
        } else if (age > 1.5 && a->calls.load(std::memory_order_relaxed) == 0 && prep_val == 0) {
            a->reported.store(true, std::memory_order_relaxed);
            if (index == 0)
                plog(1, "vipose: slot 0: pose pass did not run for skeleton");
            if (index > 0)
                retire_slot(sl);
        }
    }
    if (!logged && g.log_t >= 5.0 && prep_val == 1) {
        logged = true;
        int busy = 0;
        for (Slot& s2 : g.slots)
            if (s2.cur.load(std::memory_order_relaxed))
                ++busy;
        const int npc_c = g.npc_cloth_hits.exchange(0, std::memory_order_relaxed);
        const int d24 = g.cloth_d2_4.exchange(0, std::memory_order_relaxed);
        const int smiss = g.cloth_sig_miss.exchange(0, std::memory_order_relaxed);
        plog(0, "vipose: %s: %d poses, %d expr, %d cloth, %d rot + %d pos written; %d peds (npc_cloth=%d d2_4=%d sig_miss=%d)",
             a->clip_name.c_str(), a->calls.load(), a->expr_calls.load(), a->cloth_calls.load(),
             a->written.load(), a->pos_written.load(), busy, npc_c, d24, smiss);
    }
}

bool check_fn(uint64_t base, const GameFn& f, const char* name)
{
    if (!base)
        return false;
    if (std::memcmp(reinterpret_cast<const void*>(base + f.rva), f.start, sizeof(f.start)) != 0) {
        plog(1, "vipose: %s does not match game build 1.0.2.1", name);
        return false;
    }
    return true;
}

// ---- lightweight 6-byte inline detour installer ---------------------------------------------------

std::vector<HANDLE> suspend_other_threads(uintptr_t guard_start, size_t guard_len)
{
    std::vector<HANDLE> held;
    const DWORD pid = GetCurrentProcessId();
    const DWORD self_tid = GetCurrentThreadId();
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    if (snap == INVALID_HANDLE_VALUE)
        return held;

    THREADENTRY32 te{};
    te.dwSize = sizeof(te);
    if (Thread32First(snap, &te)) {
        do {
            if (te.th32OwnerProcessID != pid || te.th32ThreadID == self_tid)
                continue;
            HANDLE th = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT, FALSE, te.th32ThreadID);
            if (!th)
                continue;
            if (SuspendThread(th) != static_cast<DWORD>(-1)) {
                if (guard_start && guard_len) {
                    for (int retry = 0; retry < 8; ++retry) {
                        CONTEXT ctx{};
                        ctx.ContextFlags = CONTEXT_CONTROL;
                        if (GetThreadContext(th, &ctx) && ctx.Rip >= guard_start && ctx.Rip < guard_start + guard_len) {
                            ResumeThread(th);
                            Sleep(0);
                            if (SuspendThread(th) == static_cast<DWORD>(-1)) {
                                CloseHandle(th);
                                th = nullptr;
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                }
                if (th)
                    held.push_back(th);
            } else {
                CloseHandle(th);
            }
        } while (Thread32Next(snap, &te));
    }
    CloseHandle(snap);
    return held;
}

void resume_held_threads(const std::vector<HANDLE>& held)
{
    for (HANDLE th : held) {
        ResumeThread(th);
        CloseHandle(th);
    }
}

uint8_t* alloc_near_rwx(uintptr_t target, size_t size)
{
    constexpr uintptr_t kGran = 0x10000u;
    constexpr uintptr_t kMaxDist = 0x70000000u;
    const uintptr_t anchor = target & ~(kGran - 1u);
    for (uintptr_t off = kGran; off < kMaxDist; off += kGran) {
        if (anchor > off + 0x10000u) {
            if (void* p = VirtualAlloc(reinterpret_cast<void*>(anchor - off), size,
                                       MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE))
                return static_cast<uint8_t*>(p);
        }
        if (void* p = VirtualAlloc(reinterpret_cast<void*>(anchor + off), size,
                                   MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE))
            return static_cast<uint8_t*>(p);
    }
    return nullptr;
}

void write_abs_jmp(uint8_t* dst, uintptr_t target)
{
    dst[0] = 0xFF;
    dst[1] = 0x25;
    dst[2] = 0x00;
    dst[3] = 0x00;
    dst[4] = 0x00;
    dst[5] = 0x00;
    std::memcpy(dst + 6, &target, 8);
}

bool install_detour6(uint64_t base, uint64_t rva, const uint8_t* expected, size_t expected_len,
                     void* detour_fn, void** out_orig, Detour6& rec, const char* name)
{
    const uintptr_t target = static_cast<uintptr_t>(base + rva);
    if (std::memcmp(reinterpret_cast<const void*>(target), expected, expected_len) != 0) {
        plog(1, "vipose: %s bytes mismatch (1.0.2.1 expected)", name);
        return false;
    }

    uint8_t* stub = rec.stub ? rec.stub : alloc_near_rwx(target, 64);
    if (!stub) {
        plog(1, "vipose: %s failed to allocate near trampoline", name);
        return false;
    }
    const intptr_t rel = reinterpret_cast<intptr_t>(stub) - static_cast<intptr_t>(target + 5u);
    if (rel < INT32_MIN || rel > INT32_MAX) {
        plog(1, "vipose: %s trampoline out of rel32 range", name);
        return false;
    }

    std::memcpy(rec.orig, reinterpret_cast<const void*>(target), 6);
    rec.target = target;
    rec.stub = stub;

    // Stub layout:
    //   +0..13 : abs jmp -> detour_fn
    //   +32..51: original 6 bytes (push r15; push r14; push r13/r12) + abs jmp -> target + 6
    write_abs_jmp(stub, reinterpret_cast<uintptr_t>(detour_fn));
    std::memcpy(stub + 32, rec.orig, 6);
    write_abs_jmp(stub + 32 + 6, target + 6u);
    FlushInstructionCache(GetCurrentProcess(), stub, 64);
    *out_orig = stub + 32;

    uint8_t patch[6]{};
    patch[0] = 0xE9;
    const int32_t rel32 = static_cast<int32_t>(rel);
    std::memcpy(patch + 1, &rel32, 4);
    patch[5] = 0x90;

    auto held = suspend_other_threads(target, 6);
    DWORD old_prot = 0;
    bool patched = false;
    if (VirtualProtect(reinterpret_cast<void*>(target), 6, PAGE_EXECUTE_READWRITE, &old_prot)) {
        std::memcpy(reinterpret_cast<void*>(target), patch, 6);
        DWORD unused = 0;
        VirtualProtect(reinterpret_cast<void*>(target), 6, old_prot, &unused);
        FlushInstructionCache(GetCurrentProcess(), reinterpret_cast<const void*>(target), 6);
        patched = true;
    }
    resume_held_threads(held);

    if (!patched) {
        plog(1, "vipose: %s VirtualProtect failed", name);
        return false;
    }
    rec.active = true;
    return true;
}

void remove_detour6(Detour6& rec)
{
    if (!rec.active || !rec.target)
        return;
    auto held = suspend_other_threads(rec.target, 6);
    DWORD old_prot = 0;
    if (VirtualProtect(reinterpret_cast<void*>(rec.target), 6, PAGE_EXECUTE_READWRITE, &old_prot)) {
        std::memcpy(reinterpret_cast<void*>(rec.target), rec.orig, 6);
        DWORD unused = 0;
        VirtualProtect(reinterpret_cast<void*>(rec.target), 6, old_prot, &unused);
        FlushInstructionCache(GetCurrentProcess(), reinterpret_cast<const void*>(rec.target), 6);
    }
    resume_held_threads(held);
    rec.active = false;
    // Keep rec.stub mapped in memory intentionally so any preempted thread finishing
    // a trampoline jump never faults after unhook.
}

} // namespace

// ---- C FFI for CptnTrainer Rust module ----------------------------------------------------------

extern "C" {

bool vipose_init(uint64_t game_base, const wchar_t* poses_dir_1, const wchar_t* poses_dir_2, ViLogFn log_fn)
{
    std::lock_guard<std::mutex> lock(g.api_mtx);
    if (log_fn)
        g.log_fn = log_fn;
    if (g.ready.load(std::memory_order_acquire))
        return true;

    g.stopping.store(false, std::memory_order_release);
    g.self_pid = GetCurrentProcessId();
    g.base = game_base;
    if (!g.base)
        return false;

    if (!check_fn(g.base, kHandleToEntity, "handle_to_entity") ||
        !check_fn(g.base, kPedSkeleton, "ped_skeleton_of") ||
        !check_fn(g.base, kBoneIndex, "bone_index") ||
        !check_fn(g.base, kParentOf, "parent_of")) {
        return false;
    }

    g.handle_to_entity = reinterpret_cast<HandleToEntityFn>(g.base + kHandleToEntity.rva);
    g.ped_skeleton = reinterpret_cast<PedSkeletonFn>(g.base + kPedSkeleton.rva);
    g.bone_index = reinterpret_cast<BoneIndexFn>(g.base + kBoneIndex.rva);
    g.parent_of = reinterpret_cast<ParentOfFn>(g.base + kParentOf.rva);

    g.ped_grid_ready = false;
    g.ped_pool_ready = false;
    if (check_fn(g.base, kEntityToHandle, "entity_to_handle")) {
        g.entity_to_handle = reinterpret_cast<EntityToHandleFn>(g.base + kEntityToHandle.rva);
        if (check_fn(g.base, kGetClosestPedBody, "get_closest_ped") &&
            check_fn(g.base, kQueryPedGrid, "query_ped_grid")) {
            g.query_ped_grid = reinterpret_cast<QueryPedGridFn>(g.base + kQueryPedGrid.rva);
            g.ped_grid_ready = true;
        }
        if (check_fn(g.base, kGetNearbyPedsBody, "entity_pools")) {
            g.ped_pool_ready = true;
        }
    }

    g.poses_dirs.clear();
    if (poses_dir_1 && poses_dir_1[0] != 0)
        g.poses_dirs.emplace_back(poses_dir_1);
    if (poses_dir_2 && poses_dir_2[0] != 0)
        g.poses_dirs.emplace_back(poses_dir_2);

    if (!install_detour6(g.base, kEvalPoseRva, kEvalPoseStart, sizeof(kEvalPoseStart),
                         reinterpret_cast<void*>(&on_eval_pose),
                         reinterpret_cast<void**>(&g.original), g.eval_hook, "eval_pose")) {
        return false;
    }

    bool fast_ok = false;
    bool cloth_ok = false;
    bool expr_ok = false;
    if (check_fn(g.base, kEnqueuePose, "enqueue_pose")) {
        fast_ok = install_detour6(g.base, kFastPoseJobRva, kFastPoseJobStart, sizeof(kFastPoseJobStart),
                                  reinterpret_cast<void*>(&on_fast_pose_job),
                                  reinterpret_cast<void**>(&g.fast_pose_original), g.fast_pose_hook, "fast_pose");
        cloth_ok = install_detour6(g.base, kClothJobRva, kClothJobStart, sizeof(kClothJobStart),
                                   reinterpret_cast<void*>(&on_cloth_job),
                                   reinterpret_cast<void**>(&g.cloth_original), g.cloth_hook, "cloth_job");
        expr_ok = install_detour6(g.base, kExprJobRva, kExprJobStart, sizeof(kExprJobStart),
                                  reinterpret_cast<void*>(&on_expr_job),
                                  reinterpret_cast<void**>(&g.expr_original), g.expr_hook, "expr_job");
    }

    if (!g.wheel_thread)
        g.wheel_thread = CreateThread(nullptr, 0, &wheel_thread_proc, nullptr, 0, &g.wheel_tid);

    g.initialized.store(true, std::memory_order_release);
    g.ready.store(true, std::memory_order_release);
    plog(0, "vipose: ready (pose hooked%s%s%s%s%s%s)",
         fast_ok ? ", fast pose" : "", expr_ok ? ", expr" : "",
         cloth_ok ? ", cloth" : "", g.ped_grid_ready ? ", ped grid" : "",
         g.ped_pool_ready ? ", ped pool" : "", g.wheel_thread ? ", mouse wheel" : "");
    return true;
}

bool vipose_is_ready()
{
    return g.ready.load(std::memory_order_acquire);
}

bool vipose_play(const char* clip_name, const uint8_t* handle16, bool from_loop, bool sync, bool keep_phase)
{
    if (!g.ready.load(std::memory_order_acquire) || !clip_name || !handle16)
        return false;
    std::lock_guard<std::mutex> api_lock(g.api_mtx);

    std::string cname(clip_name);
    if (cname.empty())
        return false;
    for (char c : cname) {
        if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_' || c == '-'))
            return false;
    }

    std::string err;
    std::shared_ptr<const Clip> clip = get_clip(cname, err);
    if (!clip) {
        plog(1, "vipose: %s: %s", cname.c_str(), err.empty() ? "not found" : err.c_str());
        return false;
    }

    void* ped = seh_handle_to_entity(g.handle_to_entity, handle16);
    void* state = ped ? seh_ped_skeleton(g.ped_skeleton, ped) : nullptr;
    if (!is_valid_ptr(state))
        return false;

    Slot* sl = slot_of(handle16);
    if (!sl) {
        for (Slot& s2 : g.slots) {
            if (!s2.cur.load(std::memory_order_acquire)) {
                sl = &s2;
                break;
            }
        }
    }
    if (!sl)
        return false;

    auto* a = new Active();
    a->clip_ref = clip;
    a->clip = clip.get();
    a->clip_name = cname;
    std::memcpy(a->handle, handle16, 16);
    a->ped = ped;
    a->state = state;
    a->skel_root_bone = seh_bone_index(g.bone_index, ped, joaat("SKEL_ROOT"));
    a->entry_bone.resize(clip->entries.size());
    int found = 0;
    for (size_t e = 0; e < clip->entries.size(); ++e) {
        int b = seh_bone_index(g.bone_index, ped, clip->entries[e].tag);
        if (b < 0 && clip->entries[e].alt_tag)
            b = seh_bone_index(g.bone_index, ped, clip->entries[e].alt_tag);
        a->entry_bone[e] = b;
        if (b >= 0)
            ++found;
    }

    const double now = now_s();
    a->t_created = now;
    a->t_start = now - (from_loop ? clip->intro_duration() : 0.0);
    Active* old = sl->cur.load(std::memory_order_acquire);
    if (keep_phase && old && old->clip) {
        const double old_elapsed = std::fmax(0.0, now - old->t_start);
        const double old_intro = old->clip->intro_duration();
        const double old_loop = (old->clip->frames > old->clip->loop_start && old->clip->fps > 0.0f)
                                    ? static_cast<double>(old->clip->frames - old->clip->loop_start) / old->clip->fps
                                    : 0.0;
        double phase = 0.0;
        if (old_loop > 1e-4)
            phase = (old_elapsed >= old_intro) ? std::fmod(old_elapsed - old_intro, old_loop) : std::fmod(old_elapsed, old_loop);
        const double new_intro = clip->intro_duration();
        const double new_loop = (clip->frames > clip->loop_start && clip->fps > 0.0f)
                                    ? static_cast<double>(clip->frames - clip->loop_start) / clip->fps
                                    : 0.0;
        if (new_loop > 1e-4)
            phase = std::fmod(phase, new_loop);
        a->t_start = now - (new_intro + phase);
    } else if (sync) {
        for (Slot& s2 : g.slots) {
            Active* o = s2.cur.load(std::memory_order_acquire);
            if (o && o != a && o->clip_name == cname && o->t_stop.load(std::memory_order_acquire) == 0) {
                a->t_start = o->t_start;
                break;
            }
        }
    }

    if (old) {
        if (old->state == state && old->prep.load(std::memory_order_acquire) == 1) {
            std::unique_lock<std::mutex> lock(old->mtx);
            if (prepare_from_cached(*a, *old))
                a->prep.store(1, std::memory_order_release);
        }
        a->blend_in = kBlendSwitch;
        if (old->t_stop.load(std::memory_order_acquire) == 0)
            old->t_stop.store(now + kBlendSwitch, std::memory_order_release);
        retire(sl->prev.exchange(old, std::memory_order_acq_rel));
    }

    const int index = static_cast<int>(sl - g.slots);
    {
        std::unique_lock<std::mutex> lock(sl->frame_mtx);
        sl->last_frame = nullptr;
        sl->last_ch_idx = -1;
        sl->cur.store(a, std::memory_order_release);
    }
    if (index + 1 > g.slot_hi.load(std::memory_order_relaxed))
        g.slot_hi.store(index + 1, std::memory_order_release);
    if (index == 0)
        plog(0, "vipose: play %s on slot 0 (%u frames, %d/%zu bones)",
             cname.c_str(), clip->frames, found, clip->entries.size());
    return true;
}

void vipose_set_rate(const uint8_t* handle16, float rate)
{
    if (!g.ready.load(std::memory_order_acquire) || !handle16)
        return;
    if (Slot* sl = slot_of(handle16)) {
        if (Active* cur = sl->cur.load(std::memory_order_acquire)) {
            if (rate > 0.0f && rate == rate)
                cur->rate.store(std::fmax(0.25f, std::fmin(2.20f, rate)), std::memory_order_relaxed);
        }
    }
}

void vipose_stop(const uint8_t* handle16_or_null)
{
    if (!g.ready.load(std::memory_order_acquire))
        return;
    if (handle16_or_null) {
        if (Slot* sl = slot_of(handle16_or_null))
            stop_slot(*sl);
    } else {
        for (Slot& sl : g.slots)
            stop_slot(sl);
    }
}

void vipose_set_wheel_open(bool open)
{
    g.wheel_open.store(open, std::memory_order_release);
    if (!open)
        g.wheel_accum.store(0, std::memory_order_relaxed);
}

int vipose_take_wheel_notches()
{
    const int cur = g.wheel_accum.load(std::memory_order_acquire);
    const int notches = cur / WHEEL_DELTA;
    if (notches != 0)
        g.wheel_accum.fetch_sub(notches * WHEEL_DELTA, std::memory_order_acq_rel);
    return notches;
}

int vipose_scan_peds(const uint8_t* player_handle16, float cx, float cy, float cz, float radius,
                     uint8_t* out_handles16, int max_peds)
{
    if (!g.ready.load(std::memory_order_acquire) || !out_handles16 || max_peds <= 0)
        return 0;
    if ((!g.ped_grid_ready && !g.ped_pool_ready) || !g.entity_to_handle)
        return 0;

    std::lock_guard<std::mutex> lock(g.api_mtx);
    void* player_ped = player_handle16 ? seh_handle_to_entity(g.handle_to_entity, player_handle16) : nullptr;
    if (!(radius > 1.0f))
        radius = 500.0f;

    std::vector<void*> ordered;
    ordered.reserve(1024);
    int n_grid = 0;
    if (g.ped_grid_ready) {
        std::vector<void*> gpeds(1024);
        std::vector<float> gd2(1024);
        n_grid = seh_query_ped_grid(g.base, g.query_ped_grid, cx, cy, cz, radius, gpeds.data(), gd2.data(), 1024);
        std::vector<int> idx(static_cast<size_t>(n_grid));
        for (int i = 0; i < n_grid; ++i)
            idx[static_cast<size_t>(i)] = i;
        std::sort(idx.begin(), idx.end(), [&](int a, int b) {
            return gd2[static_cast<size_t>(a)] < gd2[static_cast<size_t>(b)];
        });
        for (int i : idx)
            ordered.push_back(gpeds[static_cast<size_t>(i)]);
    }
    int n_pool = 0;
    if (g.ped_pool_ready && player_ped) {
        std::vector<void*> ppeds(1024);
        n_pool = seh_scan_entity_ped_pool(g.base, player_ped, ppeds.data(), 1024);
        for (int i = 0; i < n_pool; ++i)
            ordered.push_back(ppeds[static_cast<size_t>(i)]);
    }

    const int limit = std::min(max_peds, kSlots - 1);
    std::vector<void*> seen;
    seen.reserve(ordered.size());
    int total = 0;
    for (void* p : ordered) {
        if (!p || p == player_ped)
            continue;
        if (std::find(seen.begin(), seen.end(), p) != seen.end())
            continue;
        seen.push_back(p);
        uint8_t h[16];
        if (seh_entity_to_handle(g.entity_to_handle, p, h) && seh_handle_to_entity(g.handle_to_entity, h) == p) {
            std::memcpy(out_handles16 + static_cast<size_t>(total) * 16u, h, 16);
            ++total;
            if (total >= limit)
                break;
        }
    }
    if (total != g.last_scan_total) {
        g.last_scan_total = total;
        plog(0, "vipose: scan_peds: grid=%d pool=%d total=%d", n_grid, n_pool, total);
    }
    return total;
}

void vipose_tick(double dt)
{
    if (!g.ready.load(std::memory_order_acquire))
        return;
    std::lock_guard<std::mutex> lock(g.api_mtx);
    g.log_t += dt;
    bool logged = false;
    int new_hi = 0;
    for (int i = 0; i < kSlots; ++i) {
        tick_slot(g.slots[i], i, logged);
        if (g.slots[i].cur.load(std::memory_order_relaxed))
            new_hi = i + 1;
    }
    g.slot_hi.store(new_hi, std::memory_order_release);
    if (logged)
        g.log_t = 0;
    free_retired();
}

void vipose_shutdown()
{
    std::lock_guard<std::mutex> lock(g.api_mtx);
    g.wheel_open.store(false, std::memory_order_release);
    if (g.wheel_thread) {
        if (g.wheel_tid)
            PostThreadMessageW(g.wheel_tid, WM_QUIT, 0, 0);
        WaitForSingleObject(g.wheel_thread, 500);
        CloseHandle(g.wheel_thread);
        g.wheel_thread = nullptr;
        g.wheel_tid = 0;
    }

    if (!g.initialized.load(std::memory_order_acquire))
        return;

    g.stopping.store(true, std::memory_order_release);
    g.ready.store(false, std::memory_order_release);

    remove_detour6(g.expr_hook);
    remove_detour6(g.cloth_hook);
    remove_detour6(g.fast_pose_hook);
    remove_detour6(g.eval_hook);

    for (int i = 0; i < 100 && g.hook_in_flight.load(std::memory_order_acquire) > 0; ++i)
        Sleep(5);

    for (Slot& sl : g.slots)
        retire_slot(sl);
    g.slot_hi.store(0, std::memory_order_release);

    if (g.hook_in_flight.load(std::memory_order_acquire) == 0) {
        for (Active* a : g.retired)
            delete a;
        g.retired.clear();
        g.clips.clear();
        g.clip_used.clear();
    }

    g.initialized.store(false, std::memory_order_release);
    plog(0, "vipose: shutdown complete");
}

} // extern "C"
