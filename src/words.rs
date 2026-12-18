use crate::crypto::blake3;
use crate::util::{unhex32, Result};
use crate::{bail, err};

const LIST: &[&str] = &[
    "abbr ability able about above absence absolute abstract access accident account accuracy achieve acid acorn ",
    "acquire acrobat action actor actual acute adapted addend addition address adequate adjacent adjusted admin ",
    "adopt advance advice affect affinity against agency agnostic agree ahead airy alarm alert algebra alias align ",
    "alike allow almost along alpha alpine already also alter alumni always amber ambient amended among amortize ",
    "amount analysis ancestor anchor ancient android angular animate announce anode another answer anybody anyhow ",
    "anymore anyone anything anyway apart apparent append apple approach archive area arena argon argument arise ",
    "armor arose around array arrive arrow article ascent aside asked asleep aspen assert assign assume asterisk ",
    "atlas atomic attached attempt audit augment auto autumn avail average avoid await awake aware away awkward ",
    "axis azimuth azure babel baby back bacon badge bagel bailout balance ballet balsa bamboo banana band bang ",
    "banjo bank banner bare barley barrier base bash basil batch battery baud beacon beam bean bear beast beaver ",
    "because become been before began begin behavior behind being believe bellman below bench benefit bent berry ",
    "best beta better between beyond bias bigger bilinear billion binary bind binomial bionic birch birth bisect ",
    "bison bitmap black blank blaze blend blink blob blocker blog blond bloom blowfish blue blur boat bold bolt ",
    "bonding bonsai bonus book boolean boom boost boot border boring born borrow both bottom bound bout brace ",
    "branch brave break breeze brevity brick bridge brief bright broad broken brook brother brought browser brush ",
    "brute bubble bucket buddy budget buffalo build bulk bullseye bunch bundled burger burlap business buster busy ",
    "butter buzz bypass byte cabin cache cactus cadence cake calendar call camel canary cancel candle canine cannot ",
    "canoe canvas canyon capacity capital capped capture card care carp carrot cart carve cascade case cash casing ",
    "castle casual catalog catch category caught cause cautious cease cedar cedilla cello center certain chain ",
    "chalk change chaos charge chatty cheap check cheese chemical cherry chess chicken chili chip choice choose ",
    "chop chosen chrome chunk churn cider cipher circular citation cite citizen citrus claim clamp clang clap ",
    "clarity class clause clay clear clement clever click client cliff climbing cline clipping clobber clock clog ",
    "closure clover cluster clutter coalesce coarse cobalt cobra cocoa code coerce coherent cold collect color ",
    "column combined comet coming common compile concept conflict conjure connect constant control convert cookbook ",
    "cool copious copper copy coral core corner corpus correct cosine cosmos cost cotton cougar could count couple ",
    "course coverage coyote crane crater crawl create credit cricket critical crop cross cruft crypt crystal cubic ",
    "cultural cure curl current cursor curve custom cutoff cutting cycle cypress daemon dagger dahlia daily daisy ",
    "damage dance danger dark darling dash data date datum dawn daylight daytime deadline deal debt debugger decay ",
    "decent decimal deck declared decorate dedicate deduce deem deep deferred defined deflate degree delay delete ",
    "deliver delta demand demo denim dense deny depend deploy depth descend desert desired desktop despite detach ",
    "detect develop diagram dialog diamond diff digest digit dilute diminish dingo directly dirty discover disjoint ",
    "disk dispose disrupt dissect distance divert division dock dodge does doing dollar dolor dolphin domain domino ",
    "donate done door dotted double dove download draft dragon drain dramatic draw drift driver dropping dual duck ",
    "dump dune durably during duty dwarf dynamic each eager eagle early ease easily east easy echo edge edit effect ",
    "effort eight either eject elect elegant element eleven elide eligible elision elliptic else email ember ",
    "emerald emission emit emphasis employee empty emulate enchant encipher enclosed encode ending endless endorse ",
    "endpoint enforce engine enough enqueue ensemble ensure enter entity entry envelope epilogue epiphany epoch ",
    "equality erasure errata error escape estimate eternal ethical evacuate evaluate event every evict evidence ",
    "evolve exact example except exchange excited exclude execute exempt exercise exhaust exist exit exotic expand ",
    "expect expired explicit export express extant external extra facade face facility fact fail faint fair fake ",
    "falcon fallback false familiar fancy farmer farther fashion fast fault favor fear feasible feather feed feel ",
    "fell fence fern fetch fiber fiddle field fifty file fill film filter final finch find fine finished firebird ",
    "firmware first fist fitness five fixation fixed fixture fizz fjord flag flake flame flash flat flavor flaw ",
    "flex flight flint flip flit float florin fluid flux focal focus fold folio folklore follow foot forbid force ",
    "forest forget fork format fortune forward fossil found four fraction fragment frame freeze frequent fresh ",
    "friendly from front frost frowning frozen fruit fuchsia fugacity fulfill full function funding further fuse ",
    "fusion future fuzz gadget gain galaxy gallium game gamma garden garlic gateway gather gauss gave gecko ",
    "generate geodesic geometry gesture getting gimp ginger gist given glacier globe glossary glue glyphs gnome ",
    "goal gobble goes going gold gone gonzo good goose gopher gotten governed grabbing graceful gradient grain ",
    "grammar granite grape gravel great green grew grid grok groovy gross group grow guard guess guide gust gyro ",
    "haiku haircut half hall halt hammer handler hang happen harbor hard harmless harness harvest hash hatch have ",
    "haystack hazard hazel head health heap heart heavy height held helix hello help here heron hickory hidden hide ",
    "hiding high hint hirsute history hitting hold hole home honey honored hook hope horizon horse host hottest ",
    "house hover howl huge hull human hundred hung hunk husky hybrid hyphen iceberg icon idea identity idiom idle ",
    "igloo ignore image immortal imperial impish implied import impress inbound incident include incurred index ",
    "indigo induce inferred infinite inflate informed infra inherit inhibit initiate inject inline inner inquire ",
    "insert inside inspect install intact internal intro invalid inverse invite invoke iris island issue italic ",
    "item iterator itself ivory jack jade jaguar jargon jasmine jazz jelly jigsaw joint journal judgment jump ",
    "junction jungle juniper just kayak keep kept kernel kettle keyboard keyring keyword kick kilobyte kinds ",
    "kinetic kiwi knew knot known koala kurtosis label lack lagged lagoon laid lambda land language lantern laptop ",
    "large lasso last latch latest latter launch lava layer layout lazily lazy leading leaf leak lean leap learn ",
    "least leave lecture leeway left legacy legend legibly lemon lend length lenient less letter level lexeme ",
    "lexical liable library lifetime lift ligature like lily limb lime limit linen link lint lion list literal ",
    "little lively living loader local lock logger logic logo lone long look loop loose lose losing loss lost lotus ",
    "lower lucid lucky luminous lunar lynx machine macro made magenta magic magnet mail main major make making ",
    "manager mango manifest manner mantissa manual many maple mapping marble margin marimba marker mask mass master ",
    "match mate matrix matter mature maximum maybe meadow mean measure mechanic medium meet mega melon member ",
    "memory mention meow mere meridian mesa meson message metadata meteor metric micro middle midnight midpoint ",
    "might million mind mine minimum minor mint minus mirror mismatch missed mistake misuse mixed mixture mnemonic ",
    "mocha mock modal mode modify module mold mole moment monadic money monitor monkey month moon moose more morph ",
    "moss most mountain mouse mouth movable moved moving much muenster multiple mumble music must mutate mute ",
    "mutter mutual myself naive name narrow native natural navigate near nebula nectar need negative neighbor neon ",
    "nest nettle network neutral never newline news next niceness nickel nine ninth nobody noisy nonce nonempty ",
    "nonsense nonzero noon normal notation nothing notice noun nova nowhere nuke null number numeric nutmeg oasis ",
    "obey object oblique oblong oboe obscure observed obsolete obstruct obtain obvious occur ocean octal octet ",
    "offer official offload offset often okay olive omega omission omitted onboard once oncoming ongoing onion ",
    "online onto onyx oops opacity opcode opening operator opinion opposite option opus oracular orange orbit ",
    "orchid order ordinary origami orphan other otter ought outbound outcome outflow outline outmost output outside ",
    "overflow owner pacer package padding page paid painting pair pale palm pamphlet panda panel papaya parallel ",
    "parent parity parking parrot parse part pass past patch patent path pattern pause payload payment peach peak ",
    "pearl pebble pecan pedantic peek peel peer pellucid penalty people pepper percent perform perhaps period ",
    "permit person pertain phantom phase phoenix phone photo phrase physical pick picture piece pilot pine ping ",
    "pink pinned pipe pithy pivot pixel pizza place plain planet plasma platform playback pledge plenty plot plucky ",
    "plugin plum plural plus pocket point polar pole policy poll polo polygon pong pony pool poor popover poppy ",
    "populate port poser position possible post pound pouting power practice prairie preamble prebuilt precise ",
    "predict preempt prefix prelim premier prepare present pretzel previous price primary print prior pristine ",
    "private problem process product profit program prohibit project prologue promote proof property protocol ",
    "provided proxy prudent prune pseudo publish puffin pull pulse pumpkin pure purge purl purpose push putting ",
    "qualify quantity quartz quasar query question queue quick quiet quill quintic quirk quite quote rabbit race ",
    "racing racy radar radix ragged raid railroad rain raise ramp random range rank raptor rare raster rate ratio ",
    "raven reached reading real reap reason rebuild received recipe reclaim record recreate recur recycle redact ",
    "redo reduce reef refer reflect reformed refract regard regex register regress regular reject relative release ",
    "reliably rely remain remedy removed render renew reopen repair repeated report require resample reserved ",
    "resident resolved response rest result retain retract returned reverse revision revoke rewind rhino rich riff ",
    "right ring rise risk river roaming robin robust rocket role rolled room root rotate rough round routine rowing ",
    "royalty ruby rule rune running runtime runway rust safe saffron sage said sake sale salmon salsa salt samba ",
    "same sample sand sane sanity sapphire satin save saving saying scale scan scarce scatter scavenge scenario ",
    "scheme school scope score scratch screen script scroll scrub seafood search second secret sector security seed ",
    "seeing seem seen segment seldom select self sell semantic seminar send sense sent separate septic sequoia ",
    "series sermon server sesame session setting setup several shadow shake shall shape share shebang shell shift ",
    "shim shine shipped short shot should show shred shrink shuffle shutdown sibling side sierra sign silent silk ",
    "silver similar simple simulate since single sink siren site sitting size sizing skeleton sketch skew skill ",
    "skin skipping slab slack slash slate slept slice slide slight slim slip slog slop slot slow slurp small smart ",
    "smile smoke smooth snake snapshot sniff snippet snow soap socket soft solar sold solely solid solve some ",
    "songbird sonic soon sorry sort sought sound soup source space span sparrow spawn speak specific speed spelling ",
    "spent spheroid sphinx spill spin spirit splay split sponsor sporadic spotted spread spring spruce spurious ",
    "squeeze squid stable stack staff stage stale stamp standard star state stay steady stem step stereo steward ",
    "sticky stiff still stock stomp stone stop storm strategy stream string strong stub stuck study stuff style ",
    "subclass subject subset subtle subunit success such suffix sugar suggest suite summit sunder sunset super ",
    "support sure surfing surplus survive suspend swan swap sweep swept swig swimming swing switch swizzle symbol ",
    "sync synonym syntax sysop system table tabulate tagged tail tainted take taking tale talk tally tango tarball ",
    "target task tasty teacher tech tell template tenacity tend tensor tenth term ternary terse test text than that ",
    "their them then theory there these they thick thing third thistle thorn those though thread throw thrust thumb ",
    "thunder thus thwart ticket tidy tiger tight tilde tile tiling till timber time timing tinged tiny tipping ",
    "title toast today together toggle token told tolerant tone took tool topaz topmost topology tornado torture ",
    "total touch tour towards trace trade traffic trait tramp transfer trap treated tree trial tricky tried trigger ",
    "trimmed trio triple trivial trouble trove true truly trunk trust truth trying tulip tundra tune tunnel tuple ",
    "turbo turn turtle tutorial tuxedo twain twelve twenty twice type typing typo ultimate ultra umber umbrella ",
    "unary unblock unbound unclear uncommon undergo unequal unfair unify unique unity unknown unless unlink unload ",
    "unlucky unpack unread unroll unsafe unset unstable until unusual upcoming upgrade upload upon upper upstream ",
    "upward urgency usable usage used useful user usual utility vacuum valid valley value vanish variable vary vast ",
    "vector velocity velvet vendor venture verbose verify version vertical very viable vice video view violet ",
    "virtual visible vista vivid void volatile volcano voltage volume wait waive wake walk walnut want warm warning ",
    "warranty waste watch wave weak weather weave website weed weekly weight welcome well went were whale what ",
    "wheel when where whether which while whine white whoever whole whom whose wide width wiki wildcard willow ",
    "wince wind wine winner wipe wire wise wish with wolf wording works world worry worst worth would wrapper ",
    "written wrong wrote yarrow year yellow yield your zebra zephyr zero zinc zipped zone zoom ",
];

pub fn all() -> Vec<&'static str> {
    LIST.iter().flat_map(|l| l.split_whitespace()).collect()
}

pub const COUNT: usize = 26;
pub const OLD_COUNT: usize = 24;
const CHECK_BITS: usize = COUNT * 11 - 256;

fn old_checksum(seed: &[u8; 32]) -> u8 {
    blake3::hash_parts("ehiko recovery words", &[seed])[0]
}

const CRC_POLY: u32 = 0x2030_B9C7;
const CRC_MASK: u32 = (1 << CHECK_BITS) - 1;

fn check_bits(seed: &[u8; 32]) -> Vec<u8> {
    let mut crc = CRC_MASK;
    for bit in seed_bits(seed) {
        let top = ((crc >> (CHECK_BITS - 1)) & 1) as u8 ^ bit;
        crc = (crc << 1) & CRC_MASK;
        if top == 1 {
            crc ^= CRC_POLY;
        }
    }
    crc ^= CRC_MASK;
    (0..CHECK_BITS).rev().map(|i| ((crc >> i) & 1) as u8).collect()
}

fn seed_bits(seed: &[u8; 32]) -> Vec<u8> {
    seed.iter().flat_map(|b| (0..8).rev().map(move |i| (b >> i) & 1)).collect()
}

fn to_words(bits: &[u8]) -> Vec<&'static str> {
    let list = all();
    bits.chunks(11).map(|c| list[c.iter().fold(0usize, |n, b| (n << 1) | *b as usize)]).collect()
}

pub fn encode(seed: &[u8; 32]) -> Vec<&'static str> {
    let mut bits = seed_bits(seed);
    bits.extend(check_bits(seed));
    to_words(&bits)
}

#[cfg(test)]
fn encode_old(seed: &[u8; 32]) -> Vec<&'static str> {
    let mut bits = seed_bits(seed);
    bits.extend(seed_bits(&[old_checksum(seed); 32]).into_iter().take(8));
    to_words(&bits)
}

fn find(list: &[&str], w: &str) -> Option<usize> {
    if let Some(i) = list.iter().position(|x| *x == w) {
        return Some(i);
    }
    if w.len() >= 4 {
        return list.iter().position(|x| x.len() >= 4 && x[..4] == w[..4]);
    }
    None
}

pub struct Decoded {
    pub seed: [u8; 32],
    pub old: bool,
}

pub fn decode(text: &str) -> Result<[u8; 32]> {
    Ok(decode_words(text)?.seed)
}

pub fn decode_words(text: &str) -> Result<Decoded> {
    let hex: String = text.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    let letters = text.chars().any(|c| c.is_ascii_alphabetic() && !c.is_ascii_hexdigit());
    if !letters && hex.len() == 64 {
        return Ok(Decoded { seed: unhex32(&hex.to_lowercase()).ok_or_else(|| err!("those recovery words aren't valid"))?, old: false });
    }
    let list = all();
    let given: Vec<String> = text
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect();
    if given.len() != COUNT && given.len() != OLD_COUNT {
        bail!("recovery words are {COUNT} words ({OLD_COUNT} from Ehiko 0.15.1 and older), and this has {}", given.len());
    }
    let mut bits = Vec::with_capacity(given.len() * 11);
    for (n, w) in given.iter().enumerate() {
        let Some(i) = find(&list, w) else { bail!("word {} ({w}) isn't one of the recovery words. Check its spelling", n + 1) };
        for k in (0..11).rev() {
            bits.push(((i >> k) & 1) as u8);
        }
    }
    let bytes: Vec<u8> = bits[..256].chunks(8).map(|c| c.iter().fold(0u8, |n, b| (n << 1) | b)).collect();
    let mut seed = [0u8; 32];
    seed.copy_from_slice(&bytes);
    let ok = if given.len() == COUNT {
        bits[256..] == check_bits(&seed)[..]
    } else {
        bits[256..].iter().fold(0u8, |n, b| (n << 1) | b) == old_checksum(&seed)
    };
    if !ok {
        bail!("these words don't add up. One of them is wrong or two are swapped");
    }
    Ok(Decoded { seed, old: given.len() == OLD_COUNT })
}

pub fn grid(seed: &[u8; 32]) -> String {
    let w = encode(seed);
    let mut out = String::new();
    for row in w.chunks(4).enumerate() {
        for (col, word) in row.1.iter().enumerate() {
            out.push_str(&format!("{:>4}. {:<10}", row.0 * 4 + col + 1, word));
        }
        out = out.trim_end().to_string();
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_sound() {
        let l = all();
        assert_eq!(l.len(), 2048);
        let mut prefixes: Vec<&str> = l.iter().map(|w| &w[..4]).collect();
        prefixes.sort();
        prefixes.dedup();
        assert_eq!(prefixes.len(), 2048);
        assert!(l.iter().all(|w| (4..=8).contains(&w.len()) && w.chars().all(|c| c.is_ascii_lowercase())));
        assert!(l.windows(2).all(|p| p[0] < p[1]));
    }

    fn seeds() -> Vec<[u8; 32]> {
        let mut v = vec![[0u8; 32], [255u8; 32], [0x5au8; 32], *b"ehiko recovery words test seed!!"];
        v.extend((0u32..300).map(|k| blake3::hash_parts("words test seed", &[&k.to_le_bytes()])));
        v
    }

    #[test]
    fn words_round_trip_in_every_way_they_can_be_written() {
        for s in seeds() {
            let w = encode(&s);
            assert_eq!(w.len(), COUNT);
            assert_eq!(decode(&w.join(" ")).unwrap(), s);
            assert_eq!(decode(&w.join("-").to_uppercase()).unwrap(), s);
            let short: Vec<String> = w.iter().map(|x| x[..4].to_string()).collect();
            assert_eq!(decode(&short.join(" ")).unwrap(), s);
            assert_eq!(decode(&grid(&s)).unwrap(), s);
            assert!(!decode_words(&w.join(" ")).unwrap().old);
            assert_eq!(decode(&crate::util::hex(&s)).unwrap(), s);
        }
    }

    #[test]
    fn the_grid_numbers_every_word_once() {
        let g = grid(&[9u8; 32]);
        for n in 1..=COUNT {
            assert_eq!(g.matches(&format!(" {n}. ")).count() + g.starts_with(&format!("{n}. ")) as usize, 1, "{n} in\n{g}");
        }
        assert!(!g.contains(&format!(" {}. ", COUNT + 1)));
    }

    #[test]
    fn the_check_is_a_crc_that_catches_every_error_within_30_bits() {
        assert_eq!(CHECK_BITS, 30);
        assert_eq!(CRC_POLY & 1, 1, "a CRC catches every burst up to its width only if the polynomial has a constant term");
        assert_eq!(CRC_POLY >> CHECK_BITS, 0);
        let s = [0x5au8; 32];
        let mut bits = seed_bits(&s);
        bits.extend(check_bits(&s));
        let list = all();
        let words_of = |b: &[u8]| b.chunks(11).map(|c| list[c.iter().fold(0usize, |n, x| (n << 1) | *x as usize)]).collect::<Vec<_>>().join(" ");
        assert_eq!(decode(&words_of(&bits)).unwrap(), s);
        for start in 0..bits.len() {
            for len in 1..=CHECK_BITS.min(bits.len() - start) {
                for pattern in [1u64 | 1 << (len - 1), (1u64 << len) - 1, 0x2AAA_AAAA_u64 & ((1 << len) - 1) | 1 | 1 << (len - 1)] {
                    let mut x = bits.clone();
                    for k in 0..len {
                        x[start + k] ^= ((pattern >> k) & 1) as u8;
                    }
                    assert!(decode(&words_of(&x)).is_err(), "a {len}-bit error at bit {start} passed");
                }
            }
        }
    }

    #[test]
    fn every_single_wrong_word_is_caught() {
        let list = all();
        for s in seeds().into_iter().take(3) {
            let w = encode(&s);
            for i in 0..COUNT {
                for other in list.iter().filter(|x| **x != w[i]) {
                    let mut x = w.clone();
                    x[i] = other;
                    assert!(decode(&x.join(" ")).is_err(), "word {i} as {other} passed for {:?}", s);
                }
            }
        }
    }

    #[test]
    fn every_swap_of_neighbouring_words_is_caught() {
        for s in seeds() {
            let w = encode(&s);
            for i in 0..COUNT - 1 {
                if w[i] != w[i + 1] {
                    let mut x = w.clone();
                    x.swap(i, i + 1);
                    assert!(decode(&x.join(" ")).is_err(), "swap {i} of {:?} passed", s);
                }
            }
        }
    }

    #[test]
    fn swaps_further_apart_are_caught() {
        for s in seeds().into_iter().take(60) {
            let w = encode(&s);
            for i in 0..COUNT {
                for j in i + 2..COUNT {
                    if w[i] != w[j] {
                        let mut x = w.clone();
                        x.swap(i, j);
                        assert!(decode(&x.join(" ")).is_err(), "swap {i} {j} of {:?} passed", s);
                    }
                }
            }
        }
    }

    #[test]
    fn missing_extra_and_unknown_words_are_refused() {
        let w = encode(&[7u8; 32]);
        assert!(decode(&w[..COUNT - 1].join(" ")).is_err());
        assert!(decode(&w[..COUNT - 2].join(" ")).is_err(), "dropping two words must not fall back to the old format");
        let mut more = w.clone();
        more.push(w[0]);
        assert!(decode(&more.join(" ")).is_err());
        assert!(decode("zzzz ".repeat(COUNT).trim()).is_err());
        let e = decode(&w[..10].join(" ")).unwrap_err();
        assert!(e.0.contains("26 words") && e.0.contains("24"), "{}", e.0);
    }

    #[test]
    fn old_24_word_lists_still_work_and_say_so() {
        for s in seeds() {
            let old = encode_old(&s);
            assert_eq!(old.len(), OLD_COUNT);
            let d = decode_words(&old.join(" ")).unwrap();
            assert_eq!(d.seed, s);
            assert!(d.old);
            assert_eq!(encode_old(&s)[..23], encode(&s)[..23], "the new list starts with the same 23 words");
        }
    }
}
