//! Search and sort keys used by peer lists (lib_ui TextUtilities).
//! The replacement groups come from RemoveOneAccent in ui/text/text_entity.cpp.
//! Using full Unicode compatibility decomposition also folds characters that
//! the desktop client keeps distinct, including the Cyrillic short i.
use std::{collections::HashMap,sync::LazyLock};

pub(crate) mod peer;

fn unaccented(value: &str) -> String {
    static ACCENTS:LazyLock<HashMap<char,char>>=LazyLock::new(||[
        ('0',"０"),
        ('1',"１"),
        ('2',"２"),
        ('3',"３"),
        ('4',"４"),
        ('5',"５"),
        ('6',"６"),
        ('7',"７"),
        ('8',"８"),
        ('9',"９"),
        ('a',"ẚÁáÀàĂăẮắẰằẴẵẲẳÂâẤấẦầẪẫẨẩǍǎÅåǺǻÄäǞǟÃãȦȧǠǡĄąĀāẢảȀȁȂȃẠạẶặẬậḀḁȺⱥǼǽǢǣĹＡａ"),
        ('b',"ḂḃḄḅḆḇɃƀᵬƁɓƂƃＢｂ"),
        ('c',"ĆćĈĉČčĊċÇçḈḉȻȼƇƈɕＣｃ"),
        ('d',"ĎďḊḋḐḑḌḍḒḓḎḏĐđᵭƉɖƊɗƋƌȡðＤｄ"),
        ('e',"ÉƏƎǝéÈèĔĕÊêẾếỀềỄễỂểĚěËëẼẽĖėȨȩḜḝĘęĒēḖḗḔḕẺẻȄȅȆȇẸẹỆệḘḙḚḛɆɇɚɝＥｅ"),
        ('f',"ḞḟᵮƑƒＦｆ"),
        ('g',"ǴǵĞğĜĝǦǧĠġĢģḠḡǤǥƓɠＧｇ"),
        ('h',"ĤĥȞȟḦḧḢḣḨḩḤḥḪḫ̱ẖĦħⱧⱨＨｈ"),
        ('i',"ÍíÌìĬĭÎîǏǐÏïḮḯĨĩİĮįĪīỈỉȈȉȊȋỊịḬḭıƗɨＩｉ"),
        ('j',"Ĵĵ̌ǰȷɈɉʝɟʄＪｊ"),
        ('k',"ḰḱǨǩĶķḲḳḴḵƘƙⱩⱪＫｋ"),
        ('l',"ĺĽľĻļḶḷḸḹḼḽḺḻŁł̣ĿŀȽƚⱠⱡⱢɫɬɭȴＬｌ"),
        ('m',"ḾḿṀṁṂṃɱＭｍ"),
        ('n',"ŃńǸǹŇňÑñṄṅŅņṆṇṊṋṈṉƝɲȠƞɳȵＮｎ"),
        ('o',"ÓóÒòŎŏÔôỐốỒồỖỗỔổǑǒÖöȪȫŐőÕõṌṍṎṏȬȭȮȯȰȱØøǾǿǪǫǬǭŌōṒṓṐṑỎỏȌȍȎȏƠơỚớỜờỠỡỞởỢợỌọỘộƟɵＯｏ"),
        ('p',"ṔṕṖṗⱣƤƥ̃Ｐｐ"),
        ('q',"ʠɊɋＱｑ"),
        ('r',"ŔŕŘřṘṙŖŗȐȑȒȓṚṛṜṝṞṟɌɍᵲɼⱤɽɾᵳＲｒ"),
        ('s',"ßŚśṤṥŜŝŠšṦṧṠṡẛŞşṢṣṨṩȘșʂ̩Ｓｓ"),
        ('t',"̈ÞþŤťẗṪṫŢţṬṭȚțṰṱṮṯŦŧȾⱦᵵƫƬƭƮʈȶＴｔ"),
        ('u',"ÚúÙùŬŭÛûǓǔŮůÜüǗǘǛǜǙǚǕǖŰűŨũṸṹŲųŪūṺṻỦủȔȕȖȗƯưỨứỪừỮữỬửỰựỤụṲṳṶṷṴṵɄʉＵｕ"),
        ('v',"ṼṽṾṿƲʋＶｖ"),
        ('w',"ẂẃẀẁŴŵẘẄẅẆẇẈẉＷｗ"),
        ('x',"ẌẍẊẋＸｘ"),
        ('y',"̊ÝýỲỳŶŷẙŸÿỸỹẎẏȲȳỶỷỴỵʏɎɏƳƴＹｙ"),
        ('z',"ŹźẐẑŽžŻżẒẓẔẕƵƶȤȥʐʑⱫⱬǮǯƺＺｚ"),
        ('е',"ё"),
    ].into_iter().flat_map(|(plain,variants)|variants.chars().map(move |c|(c,plain))).collect());
    static MARKS:LazyLock<regex::Regex>=LazyLock::new(||
        regex::Regex::new(r"[[\p{Mn}&&[\u{0000}-\u{FFFF}]]\u{0674}\u{FC5E}-\u{FC63}]").unwrap());
    if value.is_ascii() { return value.to_owned(); }
    MARKS.replace_all(value,"").chars()
        .map(|c|if c.is_ascii(){c}else{ACCENTS.get(&c).copied().unwrap_or(c)})
        .collect()
}

fn folded(value: &str) -> String {
    if value.is_ascii() { value.to_ascii_lowercase() } else { unaccented(value).to_lowercase() }
}

/// QString::compare uses UTF-16 code units even on non-Windows platforms.
pub(crate) fn sort_key(value:&str)->Vec<u16>{
    folded(value).encode_utf16().collect()
}

#[test]
fn peer_list_sort_key_preserves_script_and_utf16_order(){
    assert_eq!(sort_key("ÀbＣ"),sort_key("abc"));
    assert_eq!(sort_key("Сёма"),sort_key("сема"));
    assert_eq!(sort_key("⭐\u{FE0F}e\u{301}"),sort_key("⭐e"));
    assert_ne!(sort_key("Й"),sort_key("и"));
    assert!(sort_key("🫶")<sort_key("\u{E000}"));
}
