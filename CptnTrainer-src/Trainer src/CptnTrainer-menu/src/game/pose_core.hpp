// VI Emotes pose engine: retargets a .vian clip onto a skeleton described by its bind pose.
// Version 2 clips: per-bone world rotation deltas from a T-pose (Unity humanoid).
// Version 3 clips: per-bone world rotations of a RAGE skeleton whose bones point along their
// x axis (RDR2), intro + loop in one file, body offset in metres. No game or VISE dependency: the offline test
// and the plugin share this file.
#pragma once

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

namespace vip {

struct V3 {
    float x = 0, y = 0, z = 0;
};
struct Q {
    float x = 0, y = 0, z = 0, w = 1;
};

inline V3 operator+(V3 a, V3 b) { return {a.x + b.x, a.y + b.y, a.z + b.z}; }
inline V3 operator-(V3 a, V3 b) { return {a.x - b.x, a.y - b.y, a.z - b.z}; }
inline V3 operator*(V3 a, float s) { return {a.x * s, a.y * s, a.z * s}; }
inline float dot(V3 a, V3 b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
inline V3 cross(V3 a, V3 b) { return {a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x}; }
inline float len(V3 a) { return std::sqrt(dot(a, a)); }
inline V3 norm(V3 a)
{
    const float l = len(a);
    return l > 1e-8f ? a * (1.0f / l) : V3{};
}

inline Q mul(Q a, Q b)
{
    return {a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y, a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
            a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w, a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z};
}
inline Q conj(Q a) { return {-a.x, -a.y, -a.z, a.w}; }
inline Q qnorm(Q a)
{
    const float l = std::sqrt(a.x * a.x + a.y * a.y + a.z * a.z + a.w * a.w);
    if (!(l > 1e-8f))
        return {};
    const float s = 1.0f / l;
    return {a.x * s, a.y * s, a.z * s, a.w * s};
}
inline V3 rotate(Q q, V3 v)
{
    const Q r = mul(mul(q, Q{v.x, v.y, v.z, 0}), conj(q));
    return {r.x, r.y, r.z};
}
inline float qdot(Q a, Q b) { return a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w; }
// shortest-path normalized lerp/slerp
inline Q slerp(Q a, Q b, float t)
{
    float d = qdot(a, b);
    if (d < 0) {
        b = {-b.x, -b.y, -b.z, -b.w};
        d = -d;
    }
    if (d > 0.9995f)
        return qnorm({a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t, a.z + (b.z - a.z) * t, a.w + (b.w - a.w) * t});
    const float th = std::acos(d), s = std::sin(th);
    const float wa = std::sin((1 - t) * th) / s, wb = std::sin(t * th) / s;
    return {a.x * wa + b.x * wb, a.y * wa + b.y * wb, a.z * wa + b.z * wb, a.w * wa + b.w * wb};
}
// rotation that turns direction a into direction b (both unit)
inline Q from_to(V3 a, V3 b)
{
    const float d = dot(a, b);
    if (d < -0.9999f) {
        V3 axis = cross(a, V3{1, 0, 0});
        if (len(axis) < 1e-3f)
            axis = cross(a, V3{0, 1, 0});
        axis = norm(axis);
        return {axis.x, axis.y, axis.z, 0};
    }
    const V3 c = cross(a, b);
    return qnorm({c.x, c.y, c.z, 1 + d});
}
// quaternion of a rotation matrix given by its columns
inline Q from_columns(V3 c0, V3 c1, V3 c2)
{
    const float m00 = c0.x, m10 = c0.y, m20 = c0.z, m01 = c1.x, m11 = c1.y, m21 = c1.z, m02 = c2.x, m12 = c2.y,
                m22 = c2.z;
    const float tr = m00 + m11 + m22;
    Q q;
    if (tr > 0) {
        const float s = std::sqrt(tr + 1) * 2;
        q = {(m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, 0.25f * s};
    } else if (m00 > m11 && m00 > m22) {
        const float s = std::sqrt(1 + m00 - m11 - m22) * 2;
        q = {0.25f * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s};
    } else if (m11 > m22) {
        const float s = std::sqrt(1 + m11 - m00 - m22) * 2;
        q = {(m01 + m10) / s, 0.25f * s, (m12 + m21) / s, (m02 - m20) / s};
    } else {
        const float s = std::sqrt(1 + m22 - m00 - m11) * 2;
        q = {(m02 + m20) / s, (m12 + m21) / s, 0.25f * s, (m10 - m01) / s};
    }
    return qnorm(q);
}

inline uint32_t joaat(const char* s)
{
    uint32_t h = 0;
    for (; *s; ++s) {
        char c = *s;
        if (c >= 'A' && c <= 'Z')
            c = static_cast<char>(c - 'A' + 'a');
        h += static_cast<uint8_t>(c);
        h += h << 10;
        h ^= h >> 6;
    }
    h += h << 3;
    h ^= h >> 11;
    h += h << 15;
    return h;
}

// ---------------------------------------------------------------------------------------------
// .vian clip
// ---------------------------------------------------------------------------------------------

enum : uint32_t { kAlignNone = 0, kAlignChild = 1, kAlignParent = 2, kAlignAxis = 3, kModeMask = 3, kPelvis = 4 };
enum : uint32_t { kClipMetres = 1 };

struct Entry {
    uint32_t tag = 0;
    uint32_t alt_tag = 0;    // version 3: a second name to try (0 = none)
    int32_t parent_entry = -1;
    int32_t child_entry = -1;
    uint32_t flags = 0;
    V3 dir; // v2: T-pose direction to the child in S space (x right, y forward, z up); v3: the bone's own axis
};

struct Clip {
    float fps = 30;
    uint32_t frames = 0;
    uint32_t version = 2;
    bool loop = true;
    uint32_t loop_start = 0; // frames before it play once (the intro)
    uint32_t flags = 0;
    Q body;                  // the clip's T-pose body frame (right, forward, up) in S space
    std::vector<Entry> entries;
    std::vector<float> data; // per frame: 3 offset floats + 4 per entry
    float loop_blend = 0.0f; // tail frames over which multiplicative closure smooths the loop seam
    V3 loop_off_close{};     // off[loop_start] - off[frames - 1]
    std::vector<Q> loop_q_close; // shortest-path mul(q[loop_start], conj(q[frames - 1])), w >= 0

    [[nodiscard]] size_t stride() const { return 3 + 4 * entries.size(); }
    [[nodiscard]] float duration() const { return frames > 0 ? frames / fps : 0.0f; }
    [[nodiscard]] float intro_duration() const { return loop_start / fps; }

    bool load(const wchar_t* path, std::string& err)
    {
        FILE* f = nullptr;
        if (_wfopen_s(&f, path, L"rb") != 0 || !f) {
            err = "file not found";
            return false;
        }
        bool ok = false;
        char magic[4]{};
        uint32_t nb = 0, loopv = 0;
        if (std::fread(magic, 1, 4, f) == 4 && std::memcmp(magic, "VIAN", 4) == 0 &&
            std::fread(&version, 4, 1, f) == 1 && (version == 2 || version == 3) && std::fread(&fps, 4, 1, f) == 1 &&
            std::fread(&frames, 4, 1, f) == 1 && std::fread(&nb, 4, 1, f) == 1 &&
            std::fread(&loopv, 4, 1, f) == 1 && nb > 0 && nb < 256 && frames > 0 && frames < 100000 &&
            fps > 1 && fps < 240) {
            loop = loopv != 0;
            ok = true;
            if (version == 3)
                ok = std::fread(&loop_start, 4, 1, f) == 1 && std::fread(&flags, 4, 1, f) == 1 && loop_start < frames;
            entries.resize(nb);
            float fr[9];
            ok = ok && std::fread(fr, 4, 9, f) == 9;
            body = from_columns({fr[0], fr[1], fr[2]}, {fr[3], fr[4], fr[5]}, {fr[6], fr[7], fr[8]});
            for (auto& e : entries) {
                if (!ok)
                    break;
                float d[3];
                if (std::fread(&e.tag, 4, 1, f) != 1 || (version == 3 && std::fread(&e.alt_tag, 4, 1, f) != 1) ||
                    std::fread(&e.parent_entry, 4, 1, f) != 1 || std::fread(&e.child_entry, 4, 1, f) != 1 ||
                    std::fread(&e.flags, 4, 1, f) != 1 || std::fread(d, 4, 3, f) != 3) {
                    ok = false;
                    break;
                }
                e.dir = {d[0], d[1], d[2]};
                if (e.parent_entry >= static_cast<int32_t>(nb) || e.child_entry >= static_cast<int32_t>(nb))
                    ok = false;
            }
            if (ok) {
                data.resize(stride() * frames);
                ok = std::fread(data.data(), sizeof(float), data.size(), f) == data.size();
            }
        }
        std::fclose(f);
        if (!ok) {
            err = "not a VI Emotes pose file (version 2 or 3)";
            return false;
        }
        // Precompute C1-smooth multiplicative loop-seam closure so non-cyclic source loops wrap
        // cleanly without 1-frame bone/root snaps or quaternion hemisphere flips.
        loop_blend = 0.0f;
        loop_off_close = {};
        loop_q_close.clear();
        if (loop && frames > loop_start + 8u) {
            const size_t n_ent = entries.size();
            const float* p_end = &data[(frames - 1u) * stride()];
            const float* p_ls = &data[loop_start * stride()];
            loop_off_close = {p_ls[0] - p_end[0], p_ls[1] - p_end[1], p_ls[2] - p_end[2]};
            const float seam_off = len(loop_off_close);
            loop_q_close.resize(n_ent);
            float seam_deg = 0.0f;
            for (size_t i = 0; i < n_ent; ++i) {
                const float* e0 = p_end + 3 + 4 * i;
                const float* l0 = p_ls + 3 + 4 * i;
                const Q qe = qnorm(Q{e0[0], e0[1], e0[2], e0[3]});
                const Q ql = qnorm(Q{l0[0], l0[1], l0[2], l0[3]});
                Q qc = qnorm(mul(ql, conj(qe)));
                if (qc.w < 0.0f)
                    qc = {-qc.x, -qc.y, -qc.z, -qc.w};
                loop_q_close[i] = qc;
                const float deg = 2.0f * std::acos(std::fmin(1.0f, qc.w)) * 57.29578f;
                if (deg > seam_deg)
                    seam_deg = deg;
            }
            const float L = static_cast<float>(frames - loop_start);
            if (seam_deg > 90.0f || seam_off > 0.08f)
                loop_blend = std::fmin(10.0f, L * 0.28f);
            else if (seam_deg > 25.0f || seam_off > 0.03f)
                loop_blend = std::fmin(7.0f, L * 0.22f);
            else if (seam_deg > 5.0f || seam_off > 0.008f)
                loop_blend = std::fmin(3.0f, L * 0.15f);
        }
        return true;
    }

    // frame position at time t: the intro once, then the loop part over and over
    void frame_at(float t, uint32_t& f0, uint32_t& f1, float& a) const
    {
        float fpos = std::fmax(0.0f, t * fps);
        const float n = static_cast<float>(frames);
        const float ls = static_cast<float>(loop_start);
        if (loop && fpos >= n) {
            fpos = ls + std::fmod(fpos - ls, n - ls);
        } else if (!loop && fpos > n - 1) {
            fpos = n - 1;
        }
        f0 = static_cast<uint32_t>(fpos);
        if (f0 >= frames)
            f0 = frames - 1;
        a = fpos - std::floor(fpos);
        if (f0 + 1 < frames)
            f1 = f0 + 1;
        else
            f1 = loop ? loop_start : f0;
    }

    // offset and rotations at time t (seconds), interpolated with seamless cyclic loop closure
    void sample(float t, V3& off, std::vector<Q>& out) const
    {
        const size_t nb = entries.size();
        out.resize(nb);
        float fpos = std::fmax(0.0f, t * fps);
        const float n = static_cast<float>(frames);
        const float ls = static_cast<float>(loop_start);
        if (loop && fpos >= n) {
            fpos = ls + std::fmod(fpos - ls, n - ls);
        } else if (!loop && fpos > n - 1.0f) {
            fpos = n - 1.0f;
        }
        float bw = 0.0f;
        float fpos_c = fpos;
        if (loop && loop_blend > 0.0f && loop_q_close.size() == nb && fpos >= ls) {
            const float L = n - ls;
            const float u = fpos - ls;
            if (u > L - loop_blend) {
                const float s = std::fmax(0.0f, std::fmin(1.0f, (u - (L - loop_blend)) / loop_blend));
                bw = s * s * (3.0f - 2.0f * s);
                fpos_c = std::fmin(fpos, n - 1.0f);
            }
        }
        uint32_t f0 = static_cast<uint32_t>(fpos_c);
        if (f0 >= frames)
            f0 = frames - 1;
        const float a = fpos_c - std::floor(fpos_c);
        uint32_t f1 = (f0 + 1 < frames) ? (f0 + 1) : ((loop && bw <= 0.0f) ? loop_start : f0);
        const float* p0 = &data[f0 * stride()];
        const float* p1 = &data[f1 * stride()];
        off = {p0[0] + (p1[0] - p0[0]) * a, p0[1] + (p1[1] - p0[1]) * a, p0[2] + (p1[2] - p0[2]) * a};
        for (size_t i = 0; i < nb; ++i) {
            const float* q0 = p0 + 3 + 4 * i;
            const float* q1 = p1 + 3 + 4 * i;
            out[i] = slerp(Q{q0[0], q0[1], q0[2], q0[3]}, Q{q1[0], q1[1], q1[2], q1[3]}, a);
        }
        if (bw > 0.0f) {
            off = off + loop_off_close * bw;
            const Q id{0, 0, 0, 1};
            for (size_t i = 0; i < nb; ++i)
                out[i] = qnorm(mul(slerp(id, loop_q_close[i], bw), out[i]));
        }
    }
};

// ---------------------------------------------------------------------------------------------
// Retarget onto one skeleton
// ---------------------------------------------------------------------------------------------

struct Skeleton {
    std::vector<int> parent;      // -1 for a root
    std::vector<Q> bind_rot;      // local
    std::vector<V3> bind_pos;     // local
    std::vector<int> entry_bone;  // per clip entry: bone index or -1
};

struct Retarget {
    int bones = 0;
    std::vector<Q> bind_world_rot;
    std::vector<V3> bind_world_pos;
    std::vector<int> bone_entry;   // per bone: entry or -1
    std::vector<int> write;        // bones written, parents first
    std::vector<char> in_write;
    std::vector<Q> axis_fix;       // per entry: bone-axis convention fix (v3)
    std::vector<Q> target;         // per entry: world rotation of the bone for the clip's identity
    Q bind_basis;                  // basis from bind pose (for diagnostics)
    Q basis;                       // S space -> model space (live idle facing when available)
    V3 up_axis{0, 0, 1};           // unit up vector in model space
    float scale = 1.0f;            // clip offset units -> metres (or leg-length scale for v3)
    int pelvis = -1;
    int root_bone = -1;            // common parent of offset_bones (SKEL_ROOT) when present
    int body_bones[3]{-1, -1, -1}; // Head, L_UpperArm, R_UpperArm
    std::vector<int> offset_bones; // bones flagged in clip (pelvis, and spine root in v3)
    std::vector<int> pos_bones;    // bones that actually receive the body position offset
    std::vector<V3> pos_base;      // resting local pos of each bone in pos_bones
    std::vector<Q> idle_local_rot; // resting local rot (bind or live standing idle)
    std::vector<V3> idle_local_pos;
    std::vector<Q> idle_world_rot;
    std::vector<V3> idle_world_pos;
    int leg_bones[8]{-1, -1, -1, -1, -1, -1, -1, -1}; // L/R Thigh, Calf, Foot, Toe0
    std::vector<int> leg_chain;    // ancestors + leg_bones in parents-first order
    std::vector<int> body_chain;   // ancestors + write + leg_chain in parents-first order
    float leg_length = 0.0f;
    bool has_ground_ref = false;
    bool used_live_idle = false;
    bool used_live_basis = false;
    float ref_ankle_z = 0.0f;
    float ref_toe_z = 0.0f;
    bool has_toes = false;
    float ground_bias = 0.0f;      // subtracted along up_axis so lowest foot sits on floor
    int mapped = 0;
    int axes_same = 0, axes_flipped = 0, axes_turned = 0; // v3: how the game's bone axes compare
    float axes_median_deg = 0;
    std::string turned_detail;     // bones with >= 20 deg child offset (for diagnostics)
    std::string note;

    // scratch
    std::vector<Q> world;
    std::vector<Q> deltas;
    std::vector<Q> fk_rot;
    std::vector<V3> fk_pos;

    int entry_bone(const Skeleton& s, int e) const { return e >= 0 && e < (int)s.entry_bone.size() ? s.entry_bone[e] : -1; }

    bool is_ancestor(const Skeleton& s, int a, int b) const
    {
        for (int x = s.parent[b]; x >= 0; x = s.parent[x])
            if (x == a)
                return true;
        return false;
    }

    // Recomputes ground_bias for v3 clips so the lowest foot/toe contact across the clip
    // touches the standing ground plane (ref_ankle_z / ref_toe_z) without sinking or hovering.
    void recompute_ground_bias(const Clip& clip, const Skeleton& s)
    {
        ground_bias = 0.0f;
        has_ground_ref = false;
        if (clip.version < 3 || !(clip.flags & kClipMetres))
            return;
        const int lf = leg_bones[2], lto = leg_bones[3], rf = leg_bones[6], rto = leg_bones[7];
        if (lf < 0 || rf < 0 || pos_bones.empty() || leg_chain.empty())
            return;

        // Map bone index -> pos_bones index (-1 if not an offset target)
        std::vector<int> pos_slot(bones, -1);
        for (size_t k = 0; k < pos_bones.size(); ++k)
            if (pos_bones[k] >= 0 && pos_bones[k] < bones)
                pos_slot[pos_bones[k]] = static_cast<int>(k);

        fk_rot.assign(bones, Q{});
        fk_pos.assign(bones, V3{});
        std::vector<Q> sample_q;
        const Q bc = conj(basis);
        float min_clear = 1e9f;
        const uint32_t step = clip.frames > 400 ? 2u : 1u;
        for (uint32_t f = 0; f < clip.frames; f += step) {
            V3 off;
            clip.sample(static_cast<float>(f) / clip.fps, off, sample_q);
            V3 o = rotate(basis, off) * scale;
            o.x = std::fmax(-0.45f, std::fmin(0.45f, o.x));
            o.y = std::fmax(-0.45f, std::fmin(0.45f, o.y));
            o.z = std::fmax(-0.90f, std::fmin(0.55f, o.z));

            for (int b : leg_chain) {
                const int p = s.parent[b];
                const Q pw = p >= 0 ? fk_rot[p] : Q{};
                const int e = bone_entry[b];
                if (in_write[b]) {
                    if (e >= 0) {
                        const Q d = mul(mul(basis, sample_q[e]), bc);
                        fk_rot[b] = qnorm(mul(d, target[e]));
                    } else {
                        fk_rot[b] = qnorm(mul(pw, s.bind_rot[b]));
                    }
                } else {
                    fk_rot[b] = p >= 0 ? qnorm(mul(pw, idle_local_rot[b])) : qnorm(idle_local_rot[b]);
                }
                V3 lp = idle_local_pos[b];
                const int pk = pos_slot[b];
                if (pk >= 0 && pk < static_cast<int>(pos_base.size()))
                    lp = pos_base[pk] + rotate(conj(pw), o);
                fk_pos[b] = p >= 0 ? (fk_pos[p] + rotate(pw, lp)) : lp;
            }
            float c = std::fmin(dot(fk_pos[lf], up_axis) - ref_ankle_z, dot(fk_pos[rf], up_axis) - ref_ankle_z);
            if (has_toes) {
                if (lto >= 0)
                    c = std::fmin(c, dot(fk_pos[lto], up_axis) - ref_toe_z);
                if (rto >= 0)
                    c = std::fmin(c, dot(fk_pos[rto], up_axis) - ref_toe_z);
            }
            if (c < min_clear)
                min_clear = c;
        }
        if (min_clear < 1e8f) {
            // Keep ground bias within realistic standing-height bounds so elevated/corrupt frames
            // can never lift a ped 30+ cm into the air.
            ground_bias = std::fmax(-0.12f, std::fmin(0.15f, min_clear));
            has_ground_ref = true;
        }
    }

    // Configures the actual offset target bones, live facing direction, and standing-idle
    // ground reference pose read from the unmodified game animation frame.
    void configure_grounding(const Clip& clip, const Skeleton& s, const std::vector<int>& chosen_pos_bones,
                             const std::vector<Q>& live_lrot, const std::vector<V3>& live_lpos,
                             bool live_legs_complete = true)
    {
        used_live_idle = false;
        used_live_basis = false;
        if (static_cast<int>(live_lrot.size()) == bones && static_cast<int>(live_lpos.size()) == bones) {
            // Compute world pose of body_chain (legs + torso + shoulders + head) from live idle frame
            std::vector<Q> lwr = bind_world_rot;
            std::vector<V3> lwp = bind_world_pos;
            for (int b : body_chain) {
                const int p = s.parent[b];
                if (p < 0) {
                    lwr[b] = qnorm(live_lrot[b]);
                    lwp[b] = live_lpos[b];
                } else {
                    lwr[b] = qnorm(mul(lwr[p], live_lrot[b]));
                    lwp[b] = lwp[p] + rotate(lwr[p], live_lpos[b]);
                }
            }
            const int head = body_bones[0];
            const int lt = leg_bones[0], lf = leg_bones[2], lto = leg_bones[3];
            const int rt = leg_bones[4], rf = leg_bones[6], rto = leg_bones[7];
            bool standing = false;
            if (live_legs_complete && pelvis >= 0 && lf >= 0 && rf >= 0 && leg_length > 0.3f) {
                const float dl = dot(lwp[pelvis] - lwp[lf], up_axis);
                const float dr = dot(lwp[pelvis] - lwp[rf], up_axis);
                const float bind_ankle_z = std::fmin(dot(bind_world_pos[lf], up_axis), dot(bind_world_pos[rf], up_axis));
                const float live_ankle_z = std::fmin(dot(lwp[lf], up_axis), dot(lwp[rf], up_axis));
                bool upright = true;
                if (head >= 0) {
                    const V3 torso = norm(lwp[head] - lwp[pelvis]);
                    if (len(torso) > 0.5f && dot(torso, up_axis) < 0.90f)
                        upright = false;
                }
                if (root_bone >= 0 && root_bone < bones) {
                    if (len(live_lpos[root_bone] - s.bind_pos[root_bone]) > 0.12f)
                        upright = false;
                    const Q root_delta = mul(lwr[root_bone], conj(bind_world_rot[root_bone]));
                    if (dot(rotate(root_delta, up_axis), up_axis) < 0.96f)
                        upright = false;
                }
                standing = upright && (dl > 0.65f * leg_length && dr > 0.65f * leg_length && dl < 1.25f * leg_length &&
                                       dr < 1.25f * leg_length) &&
                           std::fabs(live_ankle_z - bind_ankle_z) <= 0.10f;
            }
            if (standing) {
                used_live_idle = true;
                for (int b : body_chain) {
                    idle_local_rot[b] = qnorm(live_lrot[b]);
                    idle_local_pos[b] = live_lpos[b];
                    idle_world_rot[b] = lwr[b];
                    idle_world_pos[b] = lwp[b];
                }
                ref_ankle_z = std::fmin(dot(lwp[lf], up_axis), dot(lwp[rf], up_axis));
                if (has_toes && lto >= 0 && rto >= 0)
                    ref_toe_z = std::fmin(dot(lwp[lto], up_axis), dot(lwp[rto], up_axis));
            }
            // Align horizontal facing (yaw) to the ped's live pose orientation (even if slightly
            // crouched or mid-transition) so the emote always faces where the ped is looking.
            const int la = body_bones[1], ra = body_bones[2];
            V3 r_sum{};
            if (la >= 0 && ra >= 0) {
                V3 r_sh = lwp[ra] - lwp[la];
                r_sh = norm(r_sh - up_axis * dot(r_sh, up_axis));
                if (len(r_sh) > 0.5f)
                    r_sum = r_sum + r_sh;
            }
            if (lt >= 0 && rt >= 0) {
                V3 r_hip = lwp[rt] - lwp[lt];
                r_hip = norm(r_hip - up_axis * dot(r_hip, up_axis));
                if (len(r_hip) > 0.5f)
                    r_sum = r_sum + r_hip;
            }
            if (len(r_sum) > 0.5f) {
                const V3 live_right = norm(r_sum - up_axis * dot(r_sum, up_axis));
                const V3 live_fwd = cross(up_axis, live_right);
                // Snap to exact model-space forward (+Y or -Y relative to bind_basis) so the
                // emote faces where the ped is looking without baking idle shoulder twist or
                // mid-turn yaw into walking emotes (which causes sideways foot-sliding).
                const V3 bind_fwd = norm(rotate(bind_basis, V3{0, 1, 0}));
                if (len(bind_fwd) > 0.5f && dot(live_fwd, bind_fwd) < 0.0f) {
                    const Q flip180{up_axis.x, up_axis.y, up_axis.z, 0.0f};
                    basis = qnorm(mul(flip180, bind_basis));
                } else {
                    basis = bind_basis;
                }
                used_live_basis = true;
                for (size_t e = 0; e < clip.entries.size(); ++e) {
                    if ((clip.entries[e].flags & kModeMask) == kAlignAxis && e < axis_fix.size())
                        target[e] = qnorm(mul(basis, axis_fix[e]));
                }
            }
        }
        if (!chosen_pos_bones.empty()) {
            pos_bones = chosen_pos_bones;
            pos_base.resize(pos_bones.size());
            for (size_t k = 0; k < pos_bones.size(); ++k) {
                const int b = pos_bones[k];
                pos_base[k] = (b >= 0 && b < bones) ? idle_local_pos[b] : V3{};
            }
        }
        recompute_ground_bias(clip, s);
    }

    bool prepare(const Clip& clip, const Skeleton& s)
    {
        bones = static_cast<int>(s.parent.size());
        bind_world_rot.assign(bones, Q{});
        bind_world_pos.assign(bones, V3{});
        for (int b = 0; b < bones; ++b) {
            const int p = s.parent[b];
            if (p >= b) {
                note = "bone order is not parents-first";
                return false;
            }
            if (p < 0) {
                bind_world_rot[b] = qnorm(s.bind_rot[b]);
                bind_world_pos[b] = s.bind_pos[b];
            } else {
                bind_world_rot[b] = qnorm(mul(bind_world_rot[p], s.bind_rot[b]));
                bind_world_pos[b] = bind_world_pos[p] + rotate(bind_world_rot[p], s.bind_pos[b]);
            }
        }
        const size_t ne = clip.entries.size();
        bone_entry.assign(bones, -1);
        mapped = 0;
        pelvis = -1;
        std::vector<int> flagged;
        for (size_t e = 0; e < ne; ++e) {
            const int b = entry_bone(s, static_cast<int>(e));
            if (b >= 0 && b < bones && bone_entry[b] < 0) {
                bone_entry[b] = static_cast<int>(e);
                ++mapped;
                if (clip.entries[e].flags & kPelvis) {
                    if (pelvis < 0)
                        pelvis = b;
                    flagged.push_back(b);
                }
            }
        }
        if (pelvis < 0 || mapped < 8) {
            note = "too few bones found (pelvis missing or fewer than 8)";
            return false;
        }
        // the offset moves the flagged bones that have no flagged ancestor (siblings move together)
        offset_bones.clear();
        for (int b : flagged) {
            bool under = false;
            for (int o : flagged)
                if (o != b && is_ancestor(s, o, b))
                    under = true;
            if (!under)
                offset_bones.push_back(b);
        }

        // model-space basis from the body: up = pelvis -> head, right = left arm -> right arm
        auto bone_of = [&](const char* name) {
            const uint32_t tag = joaat(name);
            for (size_t e = 0; e < ne; ++e)
                if (clip.entries[e].tag == tag)
                    return entry_bone(s, static_cast<int>(e));
            return -1;
        };
        const int head = bone_of("SKEL_Head"), la = bone_of("SKEL_L_UpperArm"), ra = bone_of("SKEL_R_UpperArm");
        const int lt = bone_of("SKEL_L_Thigh"), lc = bone_of("SKEL_L_Calf"), lf = bone_of("SKEL_L_Foot"), lto = bone_of("SKEL_L_Toe0");
        const int rt = bone_of("SKEL_R_Thigh"), rc = bone_of("SKEL_R_Calf"), rf = bone_of("SKEL_R_Foot"), rto = bone_of("SKEL_R_Toe0");
        body_bones[0] = head;
        body_bones[1] = la;
        body_bones[2] = ra;
        leg_bones[0] = lt;
        leg_bones[1] = lc;
        leg_bones[2] = lf;
        leg_bones[3] = lto;
        leg_bones[4] = rt;
        leg_bones[5] = rc;
        leg_bones[6] = rf;
        leg_bones[7] = rto;

        basis = Q{};
        if (head >= 0 && la >= 0 && ra >= 0) {
            const V3 up = norm(bind_world_pos[head] - bind_world_pos[pelvis]);
            V3 right = bind_world_pos[ra] - bind_world_pos[la];
            right = norm(right - up * dot(right, up));
            const V3 fwd = cross(up, right);
            if (len(up) > 0.5f && len(right) > 0.5f)
                basis = qnorm(mul(from_columns(right, fwd, up), conj(clip.body)));
        }
        bind_basis = basis;
        up_axis = norm(rotate(basis, V3{0, 0, 1}));
        if (len(up_axis) < 0.5f)
            up_axis = {0, 0, 1};

        leg_length = 0.0f;
        {
            float sum = 0.0f;
            int cnt = 0;
            if (lt >= 0 && lc >= 0 && lf >= 0) {
                sum += len(bind_world_pos[lt] - bind_world_pos[lc]) + len(bind_world_pos[lc] - bind_world_pos[lf]);
                ++cnt;
            }
            if (rt >= 0 && rc >= 0 && rf >= 0) {
                sum += len(bind_world_pos[rt] - bind_world_pos[rc]) + len(bind_world_pos[rc] - bind_world_pos[rf]);
                ++cnt;
            }
            if (cnt > 0)
                leg_length = sum / static_cast<float>(cnt);
        }

        scale = 1.0f;
        if (!(clip.flags & kClipMetres) && lf >= 0) {
            const float h = len(bind_world_pos[pelvis] - bind_world_pos[lf]);
            if (h > 0.3f && h < 3.0f)
                scale = h * 1.08f;
        } else if (clip.version >= 3 && (clip.flags & kClipMetres) && leg_length > 0.35f && leg_length < 1.5f) {
            // Scale RDR2 root translation (~0.86m leg length) to the target ped's actual leg length
            scale = std::fmax(0.70f, std::fmin(1.30f, leg_length / 0.86f));
        }

        root_bone = -1;
        if (pelvis >= 0 && s.parent[pelvis] >= 0) {
            const int cand = s.parent[pelvis];
            bool common = true;
            for (int b : offset_bones)
                if (b != cand && !is_ancestor(s, cand, b))
                    common = false;
            if (common)
                root_bone = cand;
        }

        // world rotation per entry for the clip's reference
        std::vector<Q> fix(ne, Q{});
        std::vector<char> fix_set(ne, 0);
        std::vector<float> angles;
        axes_same = axes_flipped = axes_turned = 0;
        turned_detail.clear();
        target.assign(ne, Q{});
        for (size_t e = 0; e < ne; ++e) {
            const Entry& en = clip.entries[e];
            const int b = entry_bone(s, static_cast<int>(e));
            if (b < 0)
                continue;
            const uint32_t mode = en.flags & kModeMask;
            if (mode == kAlignAxis) {
                // The clip bone points along en.dir in its own frame. Find the game bone's own
                // direction to the nearest mapped bone down the clip's chain, and turn it onto dir.
                int c = -1;
                for (int ce = en.child_entry, guard = 0; ce >= 0 && guard < 64; ce = clip.entries[ce].child_entry, ++guard) {
                    const int cb = entry_bone(s, ce);
                    if (cb >= 0 && is_ancestor(s, b, cb)) {
                        c = cb;
                        break;
                    }
                }
                Q g{};
                bool have = false;
                if (c >= 0) {
                    const V3 dw = bind_world_pos[c] - bind_world_pos[b];
                    if (len(dw) > 1e-3f) {
                        const V3 l = norm(rotate(conj(bind_world_rot[b]), dw));
                        const V3 d = norm(en.dir);
                        const float cs = std::fmax(-1.0f, std::fmin(1.0f, dot(l, d)));
                        const float deg = std::acos(cs) * 57.29578f;
                        angles.push_back(deg);
                        if (deg >= 20.0f && turned_detail.size() < 96) {
                            char tmp[32];
                            std::snprintf(tmp, sizeof(tmp), "%se%zu(%.0fd)", turned_detail.empty() ? "" : ",", e, deg);
                            turned_detail += tmp;
                        }
                        if (deg < 45.0f) {
                            ++axes_same;          // same convention (child offset < 45 deg): keep RAGE twist exactly
                        } else if (deg > 135.0f) {
                            ++axes_flipped;
                            g = Q{0, 0, 1, 0};    // pointing the other way: half turn about z
                        } else {
                            ++axes_turned;
                            g = from_to(l, d);
                        }
                        have = true;
                    }
                }
                if (!have && en.parent_entry >= 0 && fix_set[en.parent_entry])
                    g = fix[en.parent_entry];     // a leaf: like its parent
                fix[e] = g;
                fix_set[e] = 1;
                target[e] = qnorm(mul(basis, g));
                continue;
            }
            if (mode == kAlignChild) {
                const int c = entry_bone(s, en.child_entry);
                if (c >= 0) {
                    const V3 dg = norm(bind_world_pos[c] - bind_world_pos[b]);
                    const V3 du = norm(rotate(basis, en.dir));
                    if (len(dg) > 0.5f && len(du) > 0.5f)
                        fix[e] = from_to(dg, du);
                }
            } else if (mode == kAlignParent && en.parent_entry >= 0) {
                fix[e] = fix[en.parent_entry];
            }
            fix_set[e] = 1;
            target[e] = qnorm(mul(fix[e], bind_world_rot[b]));
        }
        axis_fix = fix;
        axes_median_deg = 0;
        if (!angles.empty()) {
            std::vector<float> sorted = angles;
            std::sort(sorted.begin(), sorted.end());
            axes_median_deg = sorted[sorted.size() / 2];
        }

        // bones to write: every mapped bone and every non-root ancestor of one
        in_write.assign(bones, 0);
        for (int b = 0; b < bones; ++b) {
            if (bone_entry[b] < 0)
                continue;
            for (int x = b; x >= 0 && s.parent[x] >= 0 && !in_write[x]; x = s.parent[x])
                in_write[x] = 1;
        }
        write.clear();
        for (int b = 0; b < bones; ++b)
            if (in_write[b])
                write.push_back(b);
        world.assign(bones, Q{});

        // Build leg chain (parents-first) for fast foot-height grounding
        std::vector<char> in_leg(bones, 0);
        auto mark_anc = [&](int b) {
            for (int x = b; x >= 0 && !in_leg[x]; x = s.parent[x])
                in_leg[x] = 1;
        };
        mark_anc(pelvis);
        mark_anc(root_bone);
        for (int b : offset_bones)
            mark_anc(b);
        for (int b : leg_bones)
            mark_anc(b);
        leg_chain.clear();
        for (int b = 0; b < bones; ++b)
            if (in_leg[b])
                leg_chain.push_back(b);

        // Build body chain (legs + torso + shoulders + head + written bones) for live idle facing & grounding
        std::vector<char> in_body = in_leg;
        auto mark_body = [&](int b) {
            for (int x = b; x >= 0 && !in_body[x]; x = s.parent[x])
                in_body[x] = 1;
        };
        for (int b : body_bones)
            mark_body(b);
        for (int b : write)
            mark_body(b);
        body_chain.clear();
        for (int b = 0; b < bones; ++b)
            if (in_body[b])
                body_chain.push_back(b);

        idle_local_rot = s.bind_rot;
        idle_local_pos = s.bind_pos;
        idle_world_rot = bind_world_rot;
        idle_world_pos = bind_world_pos;
        used_live_idle = false;
        used_live_basis = false;
        pos_bones = offset_bones;
        pos_base.resize(pos_bones.size());
        for (size_t k = 0; k < pos_bones.size(); ++k)
            pos_base[k] = s.bind_pos[pos_bones[k]];
        has_toes = (lto >= 0 && rto >= 0);
        if (lf >= 0 && rf >= 0) {
            ref_ankle_z = std::fmin(dot(bind_world_pos[lf], up_axis), dot(bind_world_pos[rf], up_axis));
            if (has_toes)
                ref_toe_z = std::fmin(dot(bind_world_pos[lto], up_axis), dot(bind_world_pos[rto], up_axis));
        }
        recompute_ground_bias(clip, s);
        return true;
    }

    // Local rotations for every bone in `write` (parents first) at time t, and the local
    // positions of pos_bones (defaults to offset_bones). out_rot is indexed like `write`,
    // out_pos like pos_bones.
    // Optional live_root_rot cancels any real-time tilt/rotation on SKEL_ROOT (parent < 0).
    // Optional writable + fallback_lrot keep children upright when an LOD parent has no track.
    void evaluate(const Clip& clip, const Skeleton& s, float t, std::vector<Q>& out_rot, std::vector<V3>& out_pos,
                  const Q* live_root_rot = nullptr, const uint8_t* writable = nullptr,
                  const Q* fallback_lrot = nullptr)
    {
        V3 off;
        clip.sample(t, off, deltas);
        out_rot.resize(write.size());
        const Q bc = conj(basis);
        auto parent_world = [&](int p) -> Q {
            if (p < 0)
                return Q{};
            if (in_write[p])
                return world[p];
            if (live_root_rot && s.parent[p] < 0)
                return *live_root_rot;
            return idle_world_rot[p];
        };
        for (size_t i = 0; i < write.size(); ++i) {
            const int b = write[i];
            const int p = s.parent[b];
            const Q pw = parent_world(p);
            if (writable && !writable[i]) {
                const Q actual = fallback_lrot ? fallback_lrot[i] : s.bind_rot[b];
                world[b] = qnorm(mul(pw, actual));
                out_rot[i] = actual;
                continue;
            }
            const int e = bone_entry[b];
            if (e >= 0) {
                const Q d = mul(mul(basis, deltas[e]), bc);
                world[b] = qnorm(mul(d, target[e]));
            } else {
                world[b] = qnorm(mul(pw, s.bind_rot[b]));
            }
            out_rot[i] = qnorm(mul(conj(pw), world[b]));
        }
        V3 o = rotate(basis, off) * scale;
        if (clip.flags & kClipMetres) {
            // a real body offset: allow crouches and leans, not flying off
            o.x = std::fmax(-0.45f, std::fmin(0.45f, o.x));
            o.y = std::fmax(-0.45f, std::fmin(0.45f, o.y));
            o.z = std::fmax(-0.90f, std::fmin(0.55f, o.z));
            if (has_ground_ref)
                o = o - up_axis * ground_bias;
            o.z = std::fmax(-1.10f, std::fmin(0.65f, o.z));
        } else {
            // keep the body over its feet: no more than 25 cm sideways, 40 cm down, 15 cm up
            o.x = std::fmax(-0.25f, std::fmin(0.25f, o.x));
            o.y = std::fmax(-0.25f, std::fmin(0.25f, o.y));
            o.z = std::fmax(-0.40f, std::fmin(0.15f, o.z));
        }
        out_pos.resize(pos_bones.size());
        for (size_t k = 0; k < pos_bones.size(); ++k) {
            const int b = pos_bones[k];
            const int pp = s.parent[b];
            const Q pw = parent_world(pp);
            const V3 base = k < pos_base.size() ? pos_base[k] : s.bind_pos[b];
            out_pos[k] = base + rotate(conj(pw), o);
        }
    }
};

} // namespace vip
