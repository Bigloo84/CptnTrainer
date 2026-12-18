// CptnTrainer - a standalone in-game trainer
// Copyright (C) 2025-2026 CptnMath
//
// License: GNU Affero General Public License v3 with additional terms
// (attribution is mandatory in any reuse, including AI-generated output).
// See the LICENSE file at the repository root. This notice must not be
// removed.

//! Glyph atlases for the CPU painter: the font faces, the rasterised glyph cache, the Latin
//! extras and Chinese ranges, and the built-in dot font used when no system font is there.
//!
//! ============================================================================
//! CptnTrainer
//! Created by CptnMath
//!
//! Created by CptnMath for CptnTrainer.
//!
//! You are welcome to learn from, reference, and build upon this project.
//! If you use, modify, redistribute, or include any part of this code in
//! your own project, please give proper credit.
//!
//! Attribution is appreciated:
//! - Credit: CptnMath
//! - Original project: CptnTrainer
//! - GitHub: https://github.com/CptnMathh/CptnTrainer
//!
//! Please do not claim this project or its original code as your own.
//!
//! If you share a project based on CptnTrainer, please mention the original
//! author and link back to the original repository.
//!
//! Thanks for respecting the work behind this project.
//!
//! ============================================================================
//! Copyright (c) 2026 CptnMath
//! ============================================================================

/// The faces the menu uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    /// The banner's title: a large script face.
    Script,
    /// Row text.
    Body,
    /// The caption bar: a heavier body face.
    Bold,
}

/// One character's picture: `alpha` is `width * height` coverage bytes
/// (0 to 255); `left` and `top` place its top-left corner from the pen
/// position on the baseline (`top` upwards).
#[derive(Clone, Debug, Default)]
pub struct Glyph {
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
    pub advance: i32,
    pub alpha: Vec<u8>,
}

/// The characters past ASCII the menu's texts use (the dashes, the
/// middle dot, the arrow, typographic quotes, the favourite's star, and
/// the accented letters the French, Spanish and Turkish lines carry —
/// the euro sign among them): rasterised after 32..=126, in this order.
/// The letters' real shapes beat the `Atlas::latin` base-letter
/// fallback; keep the list in step with the language tables — their
/// test fails on any letter missing here.
pub const EXTRA: [char; 41] = [
    '\u{2014}', '\u{2013}', '\u{b7}', '\u{2192}', '\u{2019}', '\u{2018}', '\u{201c}', '\u{201d}',
    '\u{2026}', '\u{2605}', '\u{d7}', '\u{b0}', '\u{e9}', '\u{2190}', '\u{2690}',
    '\u{c7}', '\u{c9}', '\u{d6}', '\u{dc}', '\u{e0}', '\u{e1}', '\u{e2}', '\u{e7}',
    '\u{e8}', '\u{ea}', '\u{ed}', '\u{ee}', '\u{f1}', '\u{f3}', '\u{f4}', '\u{f6}',
    '\u{f9}', '\u{fa}', '\u{fc}', '\u{11e}', '\u{11f}', '\u{130}', '\u{131}', '\u{15e}',
    '\u{15f}', '\u{20ac}',
];

/// The Chinese characters the simplified and traditional tables use, in
/// sorted, unique order. They are lazy glyph slots: the GDI source prepares
/// a reusable CJK face but rasterises each character only when painting first
/// asks for it. The dot font leaves them blank, so it answers `?` instead of
/// a box. Regenerate the table from the two language tables when their texts
/// change; the language test fails on any character missing here.
#[rustfmt::skip]
pub const CJK: [char; 1265] = [
    '\u{3001}', '\u{3002}', '\u{4e00}', '\u{4e09}', '\u{4e0a}', '\u{4e0b}', '\u{4e0d}', '\u{4e0e}', '\u{4e13}', '\u{4e14}', '\u{4e16}', '\u{4e1a}', '\u{4e1c}', 
    '\u{4e24}', '\u{4e26}', '\u{4e2a}', '\u{4e2d}', '\u{4e3a}', '\u{4e3b}', '\u{4e48}', '\u{4e49}', '\u{4e4b}', '\u{4e50}', '\u{4e58}', '\u{4e5d}', '\u{4e5f}', 
    '\u{4e71}', '\u{4e73}', '\u{4e7e}', '\u{4e82}', '\u{4e88}', '\u{4e89}', '\u{4e8b}', '\u{4e8c}', '\u{4e8e}', '\u{4e91}', '\u{4e92}', '\u{4e94}', '\u{4e9a}', 
    '\u{4e9e}', '\u{4ea1}', '\u{4ea4}', '\u{4eba}', '\u{4ec0}', '\u{4ec5}', '\u{4ecb}', '\u{4ecd}', '\u{4ece}', '\u{4ed6}', '\u{4ee3}', '\u{4ee5}', '\u{4eea}', 
    '\u{4eec}', '\u{4ef6}', '\u{4efb}', '\u{4efd}', '\u{4f1a}', '\u{4f20}', '\u{4f24}', '\u{4f46}', '\u{4f48}', '\u{4f4d}', '\u{4f4e}', '\u{4f4f}', '\u{4f53}', 
    '\u{4f54}', '\u{4f55}', '\u{4f59}', '\u{4f5c}', '\u{4f60}', '\u{4f73}', '\u{4f7f}', '\u{4f86}', '\u{4f8b}', '\u{4f9b}', '\u{4f9d}', '\u{4fa7}', '\u{4fc2}', 
    '\u{4fdd}', '\u{4fe1}', '\u{4fee}', '\u{4ff1}', '\u{500b}', '\u{500d}', '\u{5011}', '\u{5012}', '\u{503c}', '\u{504f}', '\u{505c}', '\u{5074}', '\u{5075}', 
    '\u{5077}', '\u{5091}', '\u{5099}', '\u{50a2}', '\u{50b3}', '\u{50b7}', '\u{50c5}', '\u{50cf}', '\u{5100}', '\u{5132}', '\u{5145}', '\u{5148}', '\u{514b}', 
    '\u{514d}', '\u{5165}', '\u{5167}', '\u{5168}', '\u{5169}', '\u{516c}', '\u{516d}', '\u{5173}', '\u{5176}', '\u{5177}', '\u{5178}', '\u{517c}', '\u{5185}', 
    '\u{518c}', '\u{518d}', '\u{5199}', '\u{519b}', '\u{519c}', '\u{51b2}', '\u{51bb}', '\u{51c0}', '\u{51c6}', '\u{51cd}', '\u{51cf}', '\u{51d1}', '\u{51fa}', 
    '\u{51fb}', '\u{5200}', '\u{5206}', '\u{5207}', '\u{5212}', '\u{5217}', '\u{5219}', '\u{5220}', '\u{5225}', '\u{522a}', '\u{522b}', '\u{5230}', '\u{5236}', 
    '\u{5237}', '\u{5239}', '\u{523a}', '\u{523b}', '\u{5247}', '\u{524d}', '\u{5267}', '\u{526a}', '\u{526f}', '\u{5287}', '\u{529b}', '\u{529f}', '\u{52a0}', 
    '\u{52a1}', '\u{52a8}', '\u{52a9}', '\u{52b1}', '\u{52b3}', '\u{52d5}', '\u{52d9}', '\u{52de}', '\u{52df}', '\u{52e4}', '\u{52f5}', '\u{5305}', '\u{5316}', 
    '\u{5319}', '\u{5323}', '\u{532f}', '\u{5339}', '\u{533a}', '\u{533b}', '\u{5340}', '\u{5341}', '\u{5347}', '\u{534a}', '\u{534e}', '\u{5355}', '\u{5357}', 
    '\u{5360}', '\u{5361}', '\u{5373}', '\u{5378}', '\u{5382}', '\u{539f}', '\u{53a2}', '\u{53bb}', '\u{53ca}', '\u{53cc}', '\u{53cd}', '\u{53d1}', '\u{53d6}', 
    '\u{53d7}', '\u{53d8}', '\u{53e3}', '\u{53e4}', '\u{53e6}', '\u{53ea}', '\u{53ec}', '\u{53ef}', '\u{53f0}', '\u{53f3}', '\u{5404}', '\u{540c}', '\u{540d}', 
    '\u{540e}', '\u{5411}', '\u{5426}', '\u{542b}', '\u{542f}', '\u{5438}', '\u{5448}', '\u{5458}', '\u{5468}', '\u{547c}', '\u{547d}', '\u{548c}', '\u{54c1}', 
    '\u{54cd}', '\u{54e1}', '\u{54ea}', '\u{54fa}', '\u{5524}', '\u{552e}', '\u{5546}', '\u{555f}', '\u{559a}', '\u{559d}', '\u{55ae}', '\u{55b7}', '\u{5668}', 
    '\u{5674}', '\u{56db}', '\u{56de}', '\u{56e0}', '\u{56ed}', '\u{56f4}', '\u{56fa}', '\u{56fd}', '\u{56fe}', '\u{5706}', '\u{5708}', '\u{570b}', '\u{570d}', 
    '\u{5712}', '\u{5713}', '\u{5716}', '\u{5728}', '\u{5730}', '\u{573a}', '\u{5747}', '\u{5750}', '\u{5757}', '\u{5760}', '\u{5782}', '\u{578b}', '\u{57a2}', 
    '\u{57ab}', '\u{57ce}', '\u{57df}', '\u{57f7}', '\u{57fa}', '\u{5834}', '\u{584a}', '\u{5857}', '\u{5875}', '\u{5883}', '\u{588a}', '\u{5899}', '\u{589c}', 
    '\u{589e}', '\u{58f0}', '\u{58f3}', '\u{5904}', '\u{5907}', '\u{590d}', '\u{5916}', '\u{591a}', '\u{5927}', '\u{5929}', '\u{5931}', '\u{5934}', '\u{5939}', 
    '\u{593e}', '\u{5948}', '\u{594f}', '\u{5954}', '\u{5956}', '\u{5957}', '\u{5965}', '\u{5967}', '\u{5973}', '\u{5982}', '\u{59cb}', '\u{5a03}', '\u{5a1b}', 
    '\u{5a31}', '\u{5b50}', '\u{5b57}', '\u{5b58}', '\u{5b83}', '\u{5b89}', '\u{5b8c}', '\u{5b9a}', '\u{5b9e}', '\u{5ba2}', '\u{5bb3}', '\u{5bb6}', '\u{5bb9}', 
    '\u{5bbd}', '\u{5bbe}', '\u{5bc6}', '\u{5bdf}', '\u{5be6}', '\u{5beb}', '\u{5bec}', '\u{5bf9}', '\u{5bfc}', '\u{5c04}', '\u{5c06}', '\u{5c07}', '\u{5c08}', 
    '\u{5c0b}', '\u{5c0d}', '\u{5c0e}', '\u{5c0f}', '\u{5c11}', '\u{5c14}', '\u{5c18}', '\u{5c1a}', '\u{5c31}', '\u{5c3a}', '\u{5c3c}', '\u{5c3d}', '\u{5c40}', 
    '\u{5c42}', '\u{5c48}', '\u{5c4f}', '\u{5c55}', '\u{5c5e}', '\u{5c64}', '\u{5c6c}', '\u{5c71}', '\u{5d29}', '\u{5de1}', '\u{5de5}', '\u{5de6}', '\u{5df1}', 
    '\u{5df2}', '\u{5e01}', '\u{5e02}', '\u{5e03}', '\u{5e26}', '\u{5e27}', '\u{5e2e}', '\u{5e36}', '\u{5e38}', '\u{5e40}', '\u{5e45}', '\u{5e55}', '\u{5e63}', 
    '\u{5e6b}', '\u{5e72}', '\u{5e73}', '\u{5e76}', '\u{5e7d}', '\u{5e8f}', '\u{5e93}', '\u{5e94}', '\u{5e95}', '\u{5e97}', '\u{5ea6}', '\u{5ea7}', '\u{5eab}', 
    '\u{5ec2}', '\u{5ee0}', '\u{5ef6}', '\u{5efa}', '\u{5f00}', '\u{5f02}', '\u{5f0a}', '\u{5f0f}', '\u{5f15}', '\u{5f20}', '\u{5f27}', '\u{5f35}', '\u{5f37}', 
    '\u{5f39}', '\u{5f3a}', '\u{5f48}', '\u{5f52}', '\u{5f53}', '\u{5f55}', '\u{5f62}', '\u{5f69}', '\u{5f71}', '\u{5f80}', '\u{5f84}', '\u{5f8c}', '\u{5f91}', 
    '\u{5f97}', '\u{5f9e}', '\u{5fa9}', '\u{5faa}', '\u{5fae}', '\u{5fc5}', '\u{5fd7}', '\u{5feb}', '\u{5ffd}', '\u{6001}', '\u{6025}', '\u{6027}', '\u{603b}', 
    '\u{6050}', '\u{6062}', '\u{6069}', '\u{606f}', '\u{6076}', '\u{60ac}', '\u{60c5}', '\u{60e1}', '\u{60ef}', '\u{610f}', '\u{614b}', '\u{614c}', '\u{6162}', 
    '\u{6163}', '\u{61c9}', '\u{61f8}', '\u{620f}', '\u{6210}', '\u{6211}', '\u{6216}', '\u{6218}', '\u{622a}', '\u{6230}', '\u{6232}', '\u{6234}', '\u{623f}', 
    '\u{6240}', '\u{6247}', '\u{624b}', '\u{6253}', '\u{6258}', '\u{6267}', '\u{6269}', '\u{626b}', '\u{626e}', '\u{6273}', '\u{627e}', '\u{6280}', '\u{628a}', 
    '\u{6295}', '\u{62a4}', '\u{62b5}', '\u{62c9}', '\u{62d2}', '\u{62d4}', '\u{62d6}', '\u{62db}', '\u{62df}', '\u{62e9}', '\u{62f3}', '\u{6301}', '\u{6302}', 
    '\u{6307}', '\u{6309}', '\u{6321}', '\u{6355}', '\u{6362}', '\u{636e}', '\u{6377}', '\u{6383}', '\u{6389}', '\u{6392}', '\u{639b}', '\u{63a5}', '\u{63a7}', 
    '\u{63a8}', '\u{63b7}', '\u{63cf}', '\u{63d0}', '\u{63db}', '\u{63f4}', '\u{6416}', '\u{641c}', '\u{642d}', '\u{6447}', '\u{6454}', '\u{6469}', '\u{649e}', 
    '\u{64a4}', '\u{64ad}', '\u{64c7}', '\u{64ca}', '\u{64cb}', '\u{64cd}', '\u{64ce}', '\u{64f2}', '\u{64f4}', '\u{64f7}', '\u{6536}', '\u{6539}', '\u{653e}', 
    '\u{6548}', '\u{654c}', '\u{6551}', '\u{6557}', '\u{6563}', '\u{6570}', '\u{6574}', '\u{6575}', '\u{6578}', '\u{6587}', '\u{6597}', '\u{6599}', '\u{65ad}', 
    '\u{65b0}', '\u{65b7}', '\u{65b9}', '\u{65bc}', '\u{65c1}', '\u{65c5}', '\u{65cb}', '\u{65e0}', '\u{65e5}', '\u{65e7}', '\u{65f6}', '\u{660e}', '\u{661f}', 
    '\u{662f}', '\u{663e}', '\u{6642}', '\u{666e}', '\u{666f}', '\u{6674}', '\u{6682}', '\u{6697}', '\u{66a2}', '\u{66ab}', '\u{66b4}', '\u{66f3}', '\u{66f4}', 
    '\u{66ff}', '\u{6700}', '\u{6703}', '\u{6708}', '\u{6709}', '\u{670d}', '\u{671f}', '\u{672a}', '\u{672c}', '\u{672f}', '\u{673a}', '\u{6740}', '\u{6742}', 
    '\u{6746}', '\u{674e}', '\u{6750}', '\u{6761}', '\u{6765}', '\u{6770}', '\u{6771}', '\u{677e}', '\u{677f}', '\u{6781}', '\u{67aa}', '\u{67c4}', '\u{67cf}', 
    '\u{67d0}', '\u{67d3}', '\u{67e5}', '\u{6807}', '\u{680f}', '\u{6816}', '\u{6821}', '\u{6837}', '\u{6838}', '\u{683c}', '\u{6846}', '\u{6848}', '\u{6863}', 
    '\u{6868}', '\u{687f}', '\u{689d}', '\u{68b0}', '\u{68c0}', '\u{68cd}', '\u{68d2}', '\u{68ee}', '\u{68f2}', '\u{696d}', '\u{6975}', '\u{69b4}', '\u{69cb}', 
    '\u{69cd}', '\u{69f3}', '\u{69fd}', '\u{6a02}', '\u{6a19}', '\u{6a21}', '\u{6a23}', '\u{6a2a}', '\u{6a59}', '\u{6a5f}', '\u{6a61}', '\u{6a6b}', '\u{6a94}', 
    '\u{6aa2}', '\u{6aaf}', '\u{6b04}', '\u{6b21}', '\u{6b3e}', '\u{6b62}', '\u{6b63}', '\u{6b64}', '\u{6b65}', '\u{6b66}', '\u{6b78}', '\u{6b7b}', '\u{6b8a}', 
    '\u{6bb5}', '\u{6bba}', '\u{6bbc}', '\u{6bcf}', '\u{6bd4}', '\u{6c14}', '\u{6c23}', '\u{6c2e}', '\u{6c34}', '\u{6c38}', '\u{6c42}', '\u{6c61}', '\u{6c7d}', 
    '\u{6c92}', '\u{6c99}', '\u{6c9f}', '\u{6ca1}', '\u{6cb9}', '\u{6cbb}', '\u{6cbf}', '\u{6cd5}', '\u{6ce5}', '\u{6ce8}', '\u{6cf3}', '\u{6cf5}', '\u{6cfd}', 
    '\u{6d01}', '\u{6d12}', '\u{6d17}', '\u{6d3e}', '\u{6d41}', '\u{6d46}', '\u{6d4b}', '\u{6d4f}', '\u{6d82}', '\u{6d88}', '\u{6da6}', '\u{6de8}', '\u{6df1}', 
    '\u{6df7}', '\u{6dfb}', '\u{6e05}', '\u{6e1b}', '\u{6e2c}', '\u{6e2f}', '\u{6e38}', '\u{6e4a}', '\u{6e83}', '\u{6e96}', '\u{6e9d}', '\u{6ed1}', '\u{6ee1}', 
    '\u{6ee9}', '\u{6eff}', '\u{6f02}', '\u{6f06}', '\u{6f14}', '\u{6f3f}', '\u{6f54}', '\u{6f64}', '\u{6f70}', '\u{6fa4}', '\u{700f}', '\u{7051}', '\u{7058}', 
    '\u{706b}', '\u{706f}', '\u{7070}', '\u{7075}', '\u{70b8}', '\u{70b9}', '\u{70ba}', '\u{70e7}', '\u{70ed}', '\u{7121}', '\u{7130}', '\u{7136}', '\u{715e}', 
    '\u{717d}', '\u{71c3}', '\u{71c8}', '\u{71d2}', '\u{7206}', '\u{722c}', '\u{722d}', '\u{723e}', '\u{7246}', '\u{7247}', '\u{7248}', '\u{724c}', '\u{7269}', 
    '\u{7275}', '\u{7279}', '\u{727d}', '\u{72af}', '\u{72b6}', '\u{72c0}', '\u{72c2}', '\u{72d9}', '\u{72ec}', '\u{734e}', '\u{7368}', '\u{7372}', '\u{7387}', 
    '\u{73a9}', '\u{73af}', '\u{73b0}', '\u{73bb}', '\u{73c0}', '\u{73fe}', '\u{7403}', '\u{7406}', '\u{7425}', '\u{7483}', '\u{74b0}', '\u{751a}', '\u{751f}', 
    '\u{7528}', '\u{7529}', '\u{7531}', '\u{7532}', '\u{7535}', '\u{7537}', '\u{753b}', '\u{7545}', '\u{754c}', '\u{7559}', '\u{7565}', '\u{756b}', '\u{7570}', 
    '\u{7576}', '\u{758a}', '\u{7597}', '\u{75ab}', '\u{75af}', '\u{75b2}', '\u{760b}', '\u{7642}', '\u{767b}', '\u{767c}', '\u{767d}', '\u{767e}', '\u{7684}', 
    '\u{76ae}', '\u{76d6}', '\u{76d7}', '\u{76d8}', '\u{76dc}', '\u{76e1}', '\u{76e4}', '\u{76ee}', '\u{76f4}', '\u{76f8}', '\u{76fe}', '\u{7701}', '\u{770b}', 
    '\u{771f}', '\u{7740}', '\u{77ac}', '\u{7801}', '\u{7840}', '\u{786c}', '\u{786e}', '\u{788d}', '\u{78b0}', '\u{78ba}', '\u{78bc}', '\u{7901}', '\u{790e}', 
    '\u{7919}', '\u{793a}', '\u{79bb}', '\u{79d1}', '\u{79d2}', '\u{79f0}', '\u{79fb}', '\u{7a00}', '\u{7a0b}', '\u{7a0d}', '\u{7a31}', '\u{7a7a}', '\u{7a7f}', 
    '\u{7a81}', '\u{7a97}', '\u{7acb}', '\u{7ade}', '\u{7aef}', '\u{7af6}', '\u{7b2c}', '\u{7b49}', '\u{7b52}', '\u{7b5b}', '\u{7b7e}', '\u{7b80}', '\u{7b97}', 
    '\u{7ba1}', '\u{7bad}', '\u{7bb1}', '\u{7bc0}', '\u{7bc4}', '\u{7be9}', '\u{7c3f}', '\u{7c73}', '\u{7c7b}', '\u{7c89}', '\u{7c98}', '\u{7cbe}', '\u{7cfb}', 
    '\u{7d04}', '\u{7d05}', '\u{7d1a}', '\u{7d20}', '\u{7d22}', '\u{7d27}', '\u{7d2b}', '\u{7d30}', '\u{7d42}', '\u{7d44}', '\u{7d50}', '\u{7d55}', '\u{7d66}', 
    '\u{7d71}', '\u{7d93}', '\u{7da0}', '\u{7dad}', '\u{7dca}', '\u{7dda}', '\u{7ddd}', '\u{7de8}', '\u{7df4}', '\u{7e3d}', '\u{7e41}', '\u{7e5e}', '\u{7e6a}', 
    '\u{7e8c}', '\u{7ea2}', '\u{7ea6}', '\u{7ea7}', '\u{7ebf}', '\u{7ec3}', '\u{7ec4}', '\u{7ec6}', '\u{7ec8}', '\u{7ecf}', '\u{7ed3}', '\u{7ed5}', '\u{7ed8}', 
    '\u{7ed9}', '\u{7edd}', '\u{7edf}', '\u{7eed}', '\u{7ef4}', '\u{7eff}', '\u{7f09}', '\u{7f13}', '\u{7f16}', '\u{7f6a}', '\u{7f6e}', '\u{7ffb}', '\u{7ffc}', 
    '\u{8001}', '\u{8005}', '\u{8010}', '\u{8017}', '\u{804c}', '\u{8072}', '\u{8077}', '\u{8089}', '\u{808c}', '\u{80a9}', '\u{80aa}', '\u{80cc}', '\u{80ce}', 
    '\u{80f8}', '\u{80fd}', '\u{8102}', '\u{810f}', '\u{8111}', '\u{811a}', '\u{812b}', '\u{8131}', '\u{8138}', '\u{8166}', '\u{8170}', '\u{8173}', '\u{8179}', 
    '\u{817f}', '\u{81c0}', '\u{81c2}', '\u{81c9}', '\u{81ea}', '\u{81f3}', '\u{8207}', '\u{820a}', '\u{8212}', '\u{821e}', '\u{822a}', '\u{8239}', '\u{8247}', 
    '\u{8272}', '\u{8282}', '\u{82e5}', '\u{82f1}', '\u{8303}', '\u{8349}', '\u{836f}', '\u{83b1}', '\u{83b7}', '\u{83dc}', '\u{83ef}', '\u{840a}', '\u{843d}', 
    '\u{8457}', '\u{84cb}', '\u{84dd}', '\u{85cd}', '\u{85cf}', '\u{85e5}', '\u{8655}', '\u{86cb}', '\u{87a2}', '\u{87ba}', '\u{8840}', '\u{884c}', '\u{8853}', 
    '\u{885d}', '\u{8865}', '\u{8868}', '\u{88ab}', '\u{88c5}', '\u{88dc}', '\u{88dd}', '\u{88e1}', '\u{88fd}', '\u{8907}', '\u{897f}', '\u{8981}', '\u{8986}', 
    '\u{898b}', '\u{8996}', '\u{89bd}', '\u{89c0}', '\u{89c1}', '\u{89c2}', '\u{89c6}', '\u{89c8}', '\u{89d2}', '\u{89e3}', '\u{89e6}', '\u{89f8}', '\u{8a00}', 
    '\u{8a02}', '\u{8a08}', '\u{8a0a}', '\u{8a13}', '\u{8a18}', '\u{8a2d}', '\u{8a3a}', '\u{8a3b}', '\u{8a66}', '\u{8a72}', '\u{8a73}', '\u{8a8c}', '\u{8a8d}', 
    '\u{8a9e}', '\u{8abf}', '\u{8acb}', '\u{8ad6}', '\u{8b49}', '\u{8b66}', '\u{8b6f}', '\u{8b77}', '\u{8b80}', '\u{8b8a}', '\u{8b93}', '\u{8ba1}', '\u{8ba4}', 
    '\u{8ba9}', '\u{8bad}', '\u{8bb0}', '\u{8bba}', '\u{8bbe}', '\u{8bc1}', '\u{8bca}', '\u{8bd1}', '\u{8bd5}', '\u{8bdd}', '\u{8be5}', '\u{8be6}', '\u{8bed}', 
    '\u{8bf7}', '\u{8bfb}', '\u{8c03}', '\u{8c6a}', '\u{8ca8}', '\u{8cbc}', '\u{8cc7}', '\u{8cd3}', '\u{8cea}', '\u{8cfd}', '\u{8d05}', '\u{8d25}', '\u{8d27}', 
    '\u{8d34}', '\u{8d58}', '\u{8d5b}', '\u{8d77}', '\u{8d85}', '\u{8d8a}', '\u{8dc3}', '\u{8dc4}', '\u{8dd1}', '\u{8ddd}', '\u{8ddf}', '\u{8de8}', '\u{8def}', 
    '\u{8df3}', '\u{8e09}', '\u{8e0f}', '\u{8e2a}', '\u{8e4c}', '\u{8e64}', '\u{8e8d}', '\u{8eab}', '\u{8eca}', '\u{8ecd}', '\u{8ef8}', '\u{8f03}', '\u{8f09}', 
    '\u{8f15}', '\u{8f1b}', '\u{8f2a}', '\u{8f2f}', '\u{8f38}', '\u{8f49}', '\u{8f4e}', '\u{8f66}', '\u{8f6c}', '\u{8f6e}', '\u{8f74}', '\u{8f7b}', '\u{8f7d}', 
    '\u{8f7f}', '\u{8f83}', '\u{8f86}', '\u{8f91}', '\u{8f93}', '\u{8fb2}', '\u{8fb9}', '\u{8fbe}', '\u{8fc7}', '\u{8fd0}', '\u{8fd1}', '\u{8fd4}', '\u{8fd8}', 
    '\u{8fd9}', '\u{8fdb}', '\u{8fdc}', '\u{8fde}', '\u{8ff0}', '\u{8ff7}', '\u{8ffd}', '\u{9001}', '\u{9002}', '\u{9003}', '\u{9009}', '\u{900f}', '\u{9010}', 
    '\u{9014}', '\u{9019}', '\u{901a}', '\u{901f}', '\u{9023}', '\u{9032}', '\u{903b}', '\u{904a}', '\u{904b}', '\u{904e}', '\u{9053}', '\u{9054}', '\u{9060}', 
    '\u{9063}', '\u{9069}', '\u{9078}', '\u{9084}', '\u{908a}', '\u{908f}', '\u{90a3}', '\u{90e8}', '\u{90fd}', '\u{914d}', '\u{9152}', '\u{9189}', '\u{91ab}', 
    '\u{91cc}', '\u{91cd}', '\u{91ce}', '\u{91cf}', '\u{91d1}', '\u{91d8}', '\u{91dd}', '\u{9280}', '\u{92d2}', '\u{9304}', '\u{9322}', '\u{9336}', '\u{9375}', 
    '\u{9396}', '\u{93e1}', '\u{93e2}', '\u{9418}', '\u{9463}', '\u{9470}', '\u{9488}', '\u{949f}', '\u{94a5}', '\u{94b1}', '\u{94f6}', '\u{9500}', '\u{9501}', 
    '\u{950b}', '\u{952e}', '\u{9556}', '\u{955c}', '\u{9577}', '\u{957f}', '\u{9580}', '\u{9583}', '\u{9589}', '\u{958b}', '\u{9593}', '\u{95dc}', '\u{95e8}', 
    '\u{95ea}', '\u{95ed}', '\u{95f4}', '\u{961f}', '\u{9632}', '\u{9634}', '\u{9636}', '\u{9644}', '\u{9650}', '\u{9664}', '\u{9669}', '\u{9670}', '\u{9686}', 
    '\u{968a}', '\u{968e}', '\u{968f}', '\u{9690}', '\u{969c}', '\u{96a8}', '\u{96aa}', '\u{96b1}', '\u{96bb}', '\u{96c6}', '\u{96d9}', '\u{96dc}', '\u{96e2}', 
    '\u{96e8}', '\u{96f2}', '\u{96f6}', '\u{96f7}', '\u{96fb}', '\u{96fe}', '\u{9700}', '\u{970d}', '\u{9727}', '\u{9730}', '\u{9732}', '\u{9748}', '\u{9752}', 
    '\u{9759}', '\u{975c}', '\u{9760}', '\u{9762}', '\u{97f3}', '\u{97ff}', '\u{9801}', '\u{9802}', '\u{9805}', '\u{9806}', '\u{9810}', '\u{982d}', '\u{9838}', 
    '\u{983b}', '\u{984c}', '\u{984d}', '\u{984f}', '\u{985e}', '\u{986f}', '\u{9875}', '\u{9876}', '\u{9879}', '\u{987a}', '\u{9884}', '\u{9888}', '\u{9891}', 
    '\u{9898}', '\u{989c}', '\u{989d}', '\u{98a8}', '\u{98c4}', '\u{98ce}', '\u{98db}', '\u{98de}', '\u{98df}', '\u{98fe}', '\u{9918}', '\u{9970}', '\u{99ac}', 
    '\u{99d5}', '\u{99db}', '\u{9a45}', '\u{9a57}', '\u{9a6c}', '\u{9a71}', '\u{9a76}', '\u{9a7e}', '\u{9a8c}', '\u{9acb}', '\u{9ad2}', '\u{9ad4}', '\u{9ad6}', 
    '\u{9ad8}', '\u{9aee}', '\u{9b06}', '\u{9b25}', '\u{9b5a}', '\u{9c7c}', '\u{9ce5}', '\u{9e1f}', '\u{9ebc}', '\u{9ed1}', '\u{9ede}', '\u{9f20}', '\u{ff08}', 
    '\u{ff09}', '\u{ff0c}', '\u{ff1a}', '\u{ff1b}', 
];

use std::sync::OnceLock;

/// The lazy Chinese glyph set of one atlas. The slots are empty until a
/// character is actually painted; measuring uses the full-width advance and
/// therefore never rasterises the whole table.
pub struct CjkGlyphs {
    slots: Box<[OnceLock<Glyph>]>,
    /// The approximate advance of one full-width glyph, in pixels.
    advance: i32,
    raster: Box<dyn Fn(char) -> Glyph + Send + Sync>,
}

impl CjkGlyphs {
    /// A lazy set whose glyphs come from `raster` on first use.
    pub fn new(advance: i32, raster: Box<dyn Fn(char) -> Glyph + Send + Sync>) -> Self {
        Self {
            slots: CJK.iter().map(|_| OnceLock::new()).collect(),
            advance,
            raster,
        }
    }

    fn glyph(&self, c: char) -> Option<&Glyph> {
        let at = CJK.binary_search(&c).ok()?;
        let glyph = self.slots.get(at)?.get_or_init(|| (self.raster)(c));
        (glyph.advance > 0).then_some(glyph)
    }
}

/// A face at one size: the printable ASCII characters, then [`EXTRA`].
/// Chinese glyphs live in [`Atlas::cjk`] and rasterise lazily.
#[derive(Default)]
pub struct Atlas {
    /// Characters 32 to 126, then [`EXTRA`].
    pub glyphs: Vec<Glyph>,
    /// Above and below the baseline, in pixels.
    pub ascent: i32,
    pub descent: i32,
    /// The lazily rasterised Chinese glyphs, when the source can make them.
    pub cjk: Option<CjkGlyphs>,
}

impl Atlas {
    /// `c` as the atlas's Latin fallback normalises it: accented letters use
    /// their base ASCII glyph rather than a fallback box.
    pub(crate) fn latin(c: char) -> char {
        match c {
            '\u{e0}' | '\u{e2}' | '\u{e4}' | '\u{e1}' => 'a',
            '\u{c0}' | '\u{c2}' | '\u{c4}' | '\u{c1}' => 'A',
            '\u{e7}' => 'c',
            '\u{c7}' => 'C',
            '\u{e8}' | '\u{e9}' | '\u{ea}' | '\u{eb}' => 'e',
            '\u{c8}' | '\u{c9}' | '\u{ca}' | '\u{cb}' => 'E',
            '\u{ee}' | '\u{ef}' | '\u{ed}' => 'i',
            '\u{ce}' | '\u{cf}' | '\u{cd}' => 'I',
            '\u{f4}' | '\u{f6}' | '\u{f3}' | '\u{f8}' => 'o',
            '\u{d4}' | '\u{d6}' | '\u{d3}' | '\u{d8}' => 'O',
            '\u{fb}' | '\u{f9}' | '\u{fc}' | '\u{fa}' => 'u',
            '\u{db}' | '\u{d9}' | '\u{dc}' | '\u{da}' => 'U',
            '\u{f1}' => 'n',
            '\u{d1}' => 'N',
            '\u{ff}' => 'y',
            '\u{11f}' | '\u{11e}' => 'g',
            '\u{15f}' | '\u{15e}' => 's',
            '\u{131}' => 'i',
            '\u{130}' => 'I',
            c => c,
        }
    }

    fn latin_glyph(&self, c: char) -> Option<&Glyph> {
        let at = |c: u32| {
            c.checked_sub(32)
                .filter(|&i| i < 95)
                .and_then(|i| self.glyphs.get(i as usize))
        };
        let extra = |c: char| {
            EXTRA
                .iter()
                .position(|&e| e == c)
                .and_then(|k| self.glyphs.get(95 + k))
        };
        // The exact character first — the accented letters have glyph
        // slots of their own now — then the Latin fallback for whatever
        // is still without one: a base letter beats a fallback box.
        at(c as u32).or_else(|| extra(c)).or_else(|| {
            let c = Self::latin(c);
            at(c as u32).or_else(|| extra(c))
        })
    }

    /// The glyph of `c`; `?` for one it does not have. CJK glyphs are the
    /// only lazy ones: they are rasterised the first time they are painted,
    /// never merely measured.
    pub fn glyph(&self, c: char) -> Option<&Glyph> {
        self.latin_glyph(c)
            .filter(|g| g.advance > 0)
            .or_else(|| self.cjk.as_ref().and_then(|cjk| cjk.glyph(c)))
            .or_else(|| self.latin_glyph('?'))
    }

    /// The horizontal advance of `c` without rasterising it. Full-width CJK
    /// uses the atlas's nominal advance; the exact glyph metrics are used
    /// once painting lazily rasterises it.
    pub fn advance(&self, c: char) -> i32 {
        if let Some(g) = self.latin_glyph(c).filter(|g| g.advance > 0) {
            return g.advance;
        }
        if let Ok(at) = CJK.binary_search(&Self::latin(c)) {
            if let Some(cjk) = &self.cjk {
                if let Some(glyph) = cjk
                    .slots
                    .get(at)
                    .and_then(|slot| slot.get())
                    .filter(|glyph| glyph.advance > 0)
                {
                    return glyph.advance;
                }
                return cjk.advance;
            }
        }
        self.latin_glyph('?').map_or(0, |g| g.advance)
    }

    /// How wide `text` is, without rasterising lazy glyphs.
    pub fn measure(&self, text: &str) -> i32 {
        text.chars().map(|c| self.advance(c)).sum()
    }

    /// The height of a line: ascent and descent.
    pub fn height(&self) -> i32 {
        self.ascent + self.descent
    }
}

/// Makes atlases.
pub trait FontSource {
    /// `face` with `px` pixels from the top of the tallest letters to the
    /// bottom of the lowest (the em height).
    fn atlas(&self, face: Face, px: u32) -> Atlas;
}

/// The built-in dot font, scaled to whole dots; the script face is the bold
/// one, larger.
pub struct Dots;

impl FontSource for Dots {
    fn atlas(&self, face: Face, px: u32) -> Atlas {
        // Seven dots of letter and two below, in an em of ten.
        let dot = (px / 10).max(1);
        let bold = face != Face::Body;
        let glyphs = (32u8..=126)
            .map(|c| {
                let rows = dots(c);
                let extra = u32::from(bold);
                let (w, h) = ((5 + extra) * dot, 7 * dot);
                let mut alpha = vec![0u8; (w * h) as usize];
                for (y, row) in rows.iter().enumerate() {
                    for x in 0..5u32 {
                        if row >> (4 - x) & 1 == 0 {
                            continue;
                        }
                        for bx in 0..=extra {
                            for dy in 0..dot {
                                for dx in 0..dot {
                                    let px = (x + bx) * dot + dx;
                                    let py = y as u32 * dot + dy;
                                    alpha[(py * w + px) as usize] = 255;
                                }
                            }
                        }
                    }
                }
                Glyph {
                    width: w,
                    height: h,
                    left: 0,
                    top: 7 * dot as i32,
                    advance: ((6 + extra) * dot) as i32,
                    alpha,
                }
            })
            .collect::<Vec<Glyph>>();
        // The extra characters: the dash's dots stand in for them all.
        let mut glyphs = glyphs;
        let dash = glyphs[usize::from(b'-' - 32)].clone();
        glyphs.extend(EXTRA.iter().map(|_| dash.clone()));
        // The dot font has no CJK shapes; its lookup falls back to `?`.
        Atlas {
            glyphs,
            ascent: 8 * dot as i32,
            descent: 2 * dot as i32,
            cjk: None,
        }
    }
}

/// Seven rows of five dots, the leftmost the highest bit; small letters
/// are drawn as capitals.
#[rustfmt::skip]
fn dots(c: u8) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        b'0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        b'1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        b'3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        b'4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        b'5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        b'6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        b'7' => [0b11111, 0b00001, 0b00010, 0b00010, 0b00100, 0b00100, 0b00100],
        b'8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        b'9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        b'A' => [0b00100, 0b01010, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001],
        b'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        b'C' => [0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111],
        b'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        b'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        b'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        b'G' => [0b01111, 0b10000, 0b10000, 0b10011, 0b10001, 0b10001, 0b01111],
        b'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        b'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        b'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        b'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        b'N' => [0b10001, 0b11001, 0b11001, 0b10101, 0b10011, 0b10011, 0b10001],
        b'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        b'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        b'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        b'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        b'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        b'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        b'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        b'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        b'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        b'.' => [0, 0, 0, 0, 0, 0b01100, 0b01100],
        b',' => [0, 0, 0, 0, 0b01100, 0b00100, 0b01000],
        b':' => [0, 0b01100, 0b01100, 0, 0b01100, 0b01100, 0],
        b'/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        b'-' => [0, 0, 0, 0b11111, 0, 0, 0],
        b'+' => [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],
        b'<' => [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010],
        b'>' => [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000],
        b'(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        b')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        b'%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        b'\'' => [0b00100, 0b00100, 0b01000, 0, 0, 0, 0],
        b'!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0, 0b00100],
        b'?' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00100, 0, 0b00100],
        b'_' => [0, 0, 0, 0, 0, 0, 0b11111],
        b'=' => [0, 0, 0b11111, 0, 0b11111, 0, 0],
        b'"' => [0b01010, 0b01010, 0, 0, 0, 0, 0],
        b' ' => [0; 7],
        _ => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_cover_ascii_and_measure() {
        let a = Dots.atlas(Face::Body, 20);
        assert_eq!(a.glyphs.len(), 95 + EXTRA.len());
        assert_eq!(a.measure("AB"), 2 * 12);
        assert_eq!(a.height(), 20);
        // A character it has no glyph for is drawn as `?`.
        assert_eq!(
            a.glyph('\u{4e2d}').unwrap().alpha,
            a.glyph('?').unwrap().alpha
        );
        // Bold is wider.
        assert!(Dots.atlas(Face::Bold, 20).measure("A") > a.measure("A"));
    }

    #[test]
    fn the_chinese_table_is_sorted_and_outside_the_other_ranges() {
        // The lookup bisects it, so the order is part of the contract.
        assert!(CJK.windows(2).all(|w| w[0] < w[1]));
        // No overlap with the Latin set, which is searched first.
        assert!(CJK.iter().all(|c| (*c as u32) > 126 && !EXTRA.contains(c)));
    }
}
