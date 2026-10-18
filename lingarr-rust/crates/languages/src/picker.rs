//! Picker inputs for 05 §8. Names and validity always come from ICU4X.
//!
//! CLDR 48.2.1 matches ICU4X 2.3's tested source tag. Coverage metadata is
//! not exposed by the runtime APIs, so retain this small language-only snapshot.
//! Source (Unicode-3.0):
//! https://github.com/unicode-org/cldr-json/blob/48.2.1/cldr-json/cldr-core/coverageLevels.json
//! Regenerate by selecting `modern`/`moderate` values, taking each key's
//! first `-`-separated subtag, de-duplicating and sorting (no region/script).

pub(super) const COVERAGE_LANGUAGES: &str =
    "af ak am ar as az ba be bg blo bn br bs ca ceb chr cs cv cy da de dsb el en eo es et eu fa fi
fil fo fr ga gd gl gu ha he hi hr hsb hu hy ia id ig is it ja jv ka kk km kn ko kok ky lo lt lv
mi mk ml mn mr ms my ne nl nn no or pa pcm pl ps pt qu rm ro ru sc sd shn si sk sl so sq sr sv
sw ta te tg th ti tk tr tt uk ur uz vec vi wo xh yo yue zh zu";

pub(super) const ALLOW_LIST: &str = "zh-CN zh-TW zh-HK zh-SG zh-MO pt-BR pt-PT pt-AO pt-MZ es-ES es-MX es-419 es-AR es-CL es-CO es-PE
es-VE fr-FR fr-CA fr-BE fr-CH fr-LU de-DE de-AT de-CH de-LU de-LI en-US en-GB en-AU en-CA en-NZ
en-IE en-IN en-ZA en-SG nl-NL nl-BE it-IT it-CH ar-EG ar-SA ar-MA ar-AE ar-LB ar-IQ ar-DZ ar-TN
ru-RU ru-BY ru-KZ ru-UA";
