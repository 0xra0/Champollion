//! Type-name mapping — port of `PscCoder::mapType` and the
//! `prettyTypeNameMap` table.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Map the compiler's type names to the forms most used by people.
/// Array types recurse: `foo[]` → mapped `foo` + `[]`.
pub fn map_type(type_name: &str) -> String {
    let type_name = type_name.replace('#', ":");
    if type_name.len() > 2
        && type_name.as_bytes()[type_name.len() - 2] == b'['
        && type_name.as_bytes()[type_name.len() - 1] == b']'
    {
        return format!("{}[]", map_type(&type_name[..type_name.len() - 2]));
    }
    let lower = type_name.to_ascii_lowercase();
    if let Some(pretty) = pretty_type_name_map().get(&lower) {
        return pretty.clone();
    }
    type_name
}

fn pretty_type_name_map() -> &'static HashMap<String, String> {
    static MAP: OnceLock<HashMap<String, String>> = OnceLock::new();
    MAP.get_or_init(|| {
        let entries: &[(&str, &str)] = &[
            // Builtin types
            ("bool", "Bool"),
            ("float", "Float"),
            ("int", "Int"),
            ("string", "String"),
            ("var", "Var"),
            // Special
            ("self", "Self"),
            // General types
            ("action", "Action"),
            ("activator", "Activator"),
            ("activemagiceffect", "ActiveMagicEffect"),
            ("actor", "Actor"),
            ("actorbase", "ActorBase"),
            ("actorvalue", "ActorValue"),
            ("alias", "Alias"),
            ("ammo", "Ammo"),
            ("apparatus", "Apparatus"),
            ("armor", "Armor"),
            ("associationtype", "AssociationType"),
            ("book", "Book"),
            ("cell", "Cell"),
            ("class", "Class"),
            ("constructibleobject", "ConstructibleObject"),
            ("container", "Container"),
            ("debug", "Debug"),
            ("door", "Door"),
            ("effectshader", "EffectShader"),
            ("enchantment", "Enchantment"),
            ("encounterzone", "EncounterZone"),
            ("explosion", "Explosion"),
            ("faction", "Faction"),
            ("flora", "Flora"),
            ("form", "Form"),
            ("formlist", "FormList"),
            ("furniture", "Furniture"),
            ("game", "Game"),
            ("globalvariable", "GlobalVariable"),
            ("hazard", "Hazard"),
            ("idle", "Idle"),
            ("imagespacemodifier", "ImageSpaceModifier"),
            ("impactdataset", "ImpactDataSet"),
            ("ingredient", "Ingredient"),
            ("key", "Key"),
            ("keyword", "Keyword"),
            ("leveledactor", "LeveledActor"),
            ("leveleditem", "LeveledItem"),
            ("leveledspell", "LeveledSpell"),
            ("light", "Light"),
            ("location", "Location"),
            ("locationalias", "LocationAlias"),
            ("locationreftype", "LocationRefType"),
            ("magiceffect", "MagicEffect"),
            ("math", "Math"),
            ("message", "Message"),
            ("miscobject", "MiscObject"),
            ("musictype", "MusicType"),
            ("objectreference", "ObjectReference"),
            ("outfit", "Outfit"),
            ("package", "Package"),
            ("perk", "Perk"),
            ("potion", "Potion"),
            ("projectile", "Projectile"),
            ("quest", "Quest"),
            ("race", "Race"),
            ("referencealias", "ReferenceAlias"),
            ("refcollectionalias", "RefCollectionAlias"),
            ("scene", "Scene"),
            ("scroll", "Scroll"),
            ("scriptobject", "ScriptObject"),
            ("shout", "Shout"),
            ("soulgem", "SoulGem"),
            ("sound", "Sound"),
            ("soundcategory", "SoundCategory"),
            ("spell", "Spell"),
            ("static", "Static"),
            ("talkingactivator", "TalkingActivator"),
            ("topic", "Topic"),
            ("topicinfo", "TopicInfo"),
            ("utility", "Utility"),
            ("visualeffect", "VisualEffect"),
            ("voicetype", "VoiceType"),
            ("weapon", "Weapon"),
            ("weather", "Weather"),
            ("wordofpower", "WordOfPower"),
            ("worldspace", "WorldSpace"),
        ];
        entries
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    })
}
