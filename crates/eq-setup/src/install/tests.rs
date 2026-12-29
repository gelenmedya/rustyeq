use super::*;
use crate::fake::Fake;

const G1: &str = "{10a86aa6-7725-47b0-b578-3f9f92a8ecb8}";
const G2: &str = "{6916459a-7e61-4737-8401-d69bba780871}";
const DEVICE_FX: &str = "{62DC1A93-AE24-464C-A43E-452F824C4250}";
const MS_FX: &str = "{637C490D-EEE3-4C0A-973F-371958802DA2}";
const SRC: &str = r"C:\build\rustyeq_apo.dll";

fn machine(guids: &[&str]) -> Fake {
    let mut f = Fake::default();
    f.add_file(Path::new(SRC), b"dll v1");
    for g in guids {
        f.set_str(&layout::fx_key(g), "{a45c254e-df1c-4efd-8020-67d146a850e0},2", "Speakers");
    }
    f
}

fn opts(g: &str) -> InstallOptions {
    let mut o = InstallOptions::new(g, SRC);
    o.version = "0.3.0".into();
    o
}

fn slot_of(f: &Fake, g: &str, slot: u32) -> Option<String> {
    f.get_str(&layout::fx_key(g), &layout::fx_value(slot))
}

#[test]
fn a_clean_device_gets_the_engine_and_remembers_nothing_under_it() {
    let mut f = machine(&[G1]);
    let r = install_with(&mut f, &opts(G1)).unwrap();
    assert_eq!((r.slot, r.original.as_str(), r.chain.as_str()), (layout::SLOT_EFX, "", ""));
    assert_eq!(slot_of(&f, G1, layout::SLOT_EFX).as_deref(), Some(layout::APO_CLSID));
    let dev = layout::device_key(G1);
    assert_eq!(f.get_dword(&dev, layout::VAL_SLOT), Some(layout::SLOT_EFX));
    assert_eq!(f.get_str(&dev, layout::VAL_ORIGINAL).as_deref(), Some(""));
    assert_eq!(f.get_str(&dev, layout::VAL_CHAIN).as_deref(), Some(""));
    // the DLL, the COM records, the unsigned-effect switch, the folders, the restart
    let dll = layout::dll_root().join("0.3.0").join(layout::DLL_NAME);
    assert_eq!(f.files.get(&dll).unwrap(), b"dll v1");
    assert_eq!(f.get_str(&clsid_key("InprocServer32"), "").unwrap(), dll.to_string_lossy());
    assert_eq!(f.get_str(&clsid_key("InprocServer32"), "ThreadingModel").as_deref(), Some("Both"));
    assert_eq!(f.get_dword(&apo_key(), "Flags"), Some(15));
    assert_eq!(f.get_dword(layout::AUDIO_KEY, layout::DISABLE_PROTECTED_AUDIODG), Some(1));
    assert!(f.dirs.contains(&layout::status_dir()));
    assert_eq!(f.acl_granted, vec![layout::data_dir()]);
    assert_eq!(f.restarts, 1);
}

#[test]
fn the_slot_holds_the_engine_with_a_default_mode_and_effects_switched_on() {
    let mut f = machine(&[G1]);
    let fx = layout::fx_key(G1);
    f.set_dword(&fx, layout::DISABLE_SYSFX, 1);
    install_with(&mut f, &opts(G1)).unwrap();
    assert_eq!(
        f.reg_get(&fx, &layout::mode_value(layout::SLOT_EFX)).unwrap(),
        Some(RegValue::Multi(vec![layout::DEFAULT_MODE.to_string()]))
    );
    assert_eq!(f.reg_get(&fx, layout::DISABLE_SYSFX).unwrap(), None);
}

#[test]
fn an_existing_mode_list_is_left_alone() {
    let mut f = machine(&[G1]);
    let fx = layout::fx_key(G1);
    let modes = RegValue::Multi(vec!["{AAAA}".into(), layout::DEFAULT_MODE.into()]);
    f.reg_set(&fx, &layout::mode_value(layout::SLOT_EFX), modes.clone()).unwrap();
    install_with(&mut f, &opts(G1)).unwrap();
    assert_eq!(f.reg_get(&fx, &layout::mode_value(layout::SLOT_EFX)).unwrap(), Some(modes));
}

#[test]
fn another_effect_in_the_slot_is_recorded_and_chained() {
    let mut f = machine(&[G1]);
    f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_EFX), DEVICE_FX);
    let r = install_with(&mut f, &opts(G1)).unwrap();
    assert_eq!((r.original.as_str(), r.chain.as_str()), (DEVICE_FX, DEVICE_FX));
}

#[test]
fn mfx_is_used_when_asked_and_efx_is_left_alone() {
    let mut f = machine(&[G1]);
    f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_EFX), DEVICE_FX);
    f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_MFX), MS_FX);
    let mut o = opts(G1);
    o.slot = layout::SLOT_MFX;
    let r = install_with(&mut f, &o).unwrap();
    assert_eq!(r.original, MS_FX);
    assert_eq!(slot_of(&f, G1, layout::SLOT_MFX).as_deref(), Some(layout::APO_CLSID));
    assert_eq!(slot_of(&f, G1, layout::SLOT_EFX).as_deref(), Some(DEVICE_FX));
}

#[test]
fn other_slots_are_refused() {
    let mut f = machine(&[G1]);
    let mut o = opts(G1);
    o.slot = layout::SLOT_GFX;
    assert!(matches!(install_with(&mut f, &o), Err(SetupError::BadSlot(2))));
    assert!(f.keys.keys().all(|k| !k.contains("rustyeq")), "nothing was written");
}

fn eapo_child(f: &mut Fake, g: &str, pre: &str, post: &str) {
    let key = format!(r"{}\{g}", layout::EAPO_CHILD_APOS);
    // the real record: a value per slot, PreMixChild, PostMixChild; "!VALUE" where a slot had nothing
    f.set_str(&key, &layout::fx_value(layout::SLOT_SFX), pre);
    f.set_str(&key, &layout::fx_value(layout::SLOT_MFX), MS_FX);
    f.set_str(&key, &layout::fx_value(layout::SLOT_EFX), "!VALUE");
    f.set_str(&key, "PreMixChild", pre);
    f.set_str(&key, "PostMixChild", post);
}

#[test]
fn equalizer_apo_post_mix_chains_its_post_mix_child() {
    let mut f = machine(&[G1]);
    eapo_child(&mut f, G1, DEVICE_FX, MS_FX);
    f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_MFX), layout::EAPO_POST_MIX_CLSID);
    let mut o = opts(G1);
    o.slot = layout::SLOT_MFX;
    let r = install_with(&mut f, &o).unwrap();
    assert_eq!(r.original, layout::EAPO_POST_MIX_CLSID, "uninstall puts Equalizer APO back");
    assert_eq!(r.chain, MS_FX);
}

#[test]
fn equalizer_apo_pre_mix_chains_the_childs_value_for_the_same_slot() {
    let mut f = machine(&[G1]);
    eapo_child(&mut f, G1, DEVICE_FX, "");
    f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_MFX), layout::EAPO_PRE_MIX_CLSID);
    let mut o = opts(G1);
    o.slot = layout::SLOT_MFX;
    let r = install_with(&mut f, &o).unwrap();
    assert_eq!((r.original.as_str(), r.chain.as_str()), (layout::EAPO_PRE_MIX_CLSID, MS_FX));
}

#[test]
fn equalizer_apo_with_nothing_underneath_chains_nothing() {
    for (slot_class, post) in [(layout::EAPO_POST_MIX_CLSID, ""), (layout::EAPO_PRE_MIX_CLSID, "")] {
        let mut f = machine(&[G1]);
        eapo_child(&mut f, G1, "", post);
        // EFX's own value is "!VALUE", PostMixChild is empty
        f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_EFX), slot_class);
        let r = install_with(&mut f, &opts(G1)).unwrap();
        assert_eq!((r.original.as_str(), r.chain.as_str()), (slot_class, ""));
    }
}

#[test]
fn equalizer_apo_without_a_child_record_chains_nothing() {
    let mut f = machine(&[G1]);
    f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_EFX), &layout::EAPO_POST_MIX_CLSID.to_lowercase());
    let r = install_with(&mut f, &opts(G1)).unwrap();
    assert_eq!(r.chain, "");
    assert!(r.original.eq_ignore_ascii_case(layout::EAPO_POST_MIX_CLSID));
}

#[test]
fn installing_again_never_records_our_own_clsid() {
    let mut f = machine(&[G1]);
    f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_EFX), DEVICE_FX);
    install_with(&mut f, &opts(G1)).unwrap();
    let r = install_with(&mut f, &opts(G1)).unwrap();
    assert_eq!((r.original.as_str(), r.chain.as_str()), (DEVICE_FX, DEVICE_FX));
    assert_eq!(f.get_str(&layout::device_key(G1), layout::VAL_ORIGINAL).as_deref(), Some(DEVICE_FX));
    uninstall_with(&mut f, G1, false).unwrap();
    assert_eq!(slot_of(&f, G1, layout::SLOT_EFX).as_deref(), Some(DEVICE_FX));
}

#[test]
fn installing_again_into_the_other_slot_restores_the_first() {
    let mut f = machine(&[G1]);
    f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_EFX), DEVICE_FX);
    install_with(&mut f, &opts(G1)).unwrap();
    let mut o = opts(G1);
    o.slot = layout::SLOT_MFX;
    install_with(&mut f, &o).unwrap();
    assert_eq!(slot_of(&f, G1, layout::SLOT_EFX).as_deref(), Some(DEVICE_FX), "the old slot is as it was");
    assert_eq!(slot_of(&f, G1, layout::SLOT_MFX).as_deref(), Some(layout::APO_CLSID));
    assert_eq!(f.get_dword(&layout::device_key(G1), layout::VAL_SLOT), Some(layout::SLOT_MFX));
}

#[test]
fn our_clsid_without_a_record_counts_as_an_empty_slot() {
    let mut f = machine(&[G1]);
    f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_EFX), &layout::APO_CLSID.to_lowercase());
    let r = install_with(&mut f, &opts(G1)).unwrap();
    assert_eq!(r.original, "");
}

#[test]
fn uninstall_restores_exactly_and_the_last_one_unregisters() {
    let mut f = machine(&[G1, G2]);
    f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_EFX), DEVICE_FX);
    let before = f.keys.get(&layout::fx_key(G1).to_lowercase()).cloned();
    install_with(&mut f, &opts(G1)).unwrap();
    install_with(&mut f, &opts(G2)).unwrap();

    uninstall_with(&mut f, G1, true).unwrap();
    assert_eq!(slot_of(&f, G1, layout::SLOT_EFX).as_deref(), Some(DEVICE_FX));
    assert!(!f.reg_key_exists(&layout::device_key(G1)));
    assert!(f.reg_key_exists(&clsid_key("")), "G2 still needs the class");
    assert!(f.reg_key_exists(&layout::device_key(G2)));

    uninstall_with(&mut f, G2, false).unwrap();
    assert_eq!(slot_of(&f, G2, layout::SLOT_EFX), None, "an empty slot is empty again");
    assert!(!f.reg_key_exists(&clsid_key("")));
    assert!(!f.reg_key_exists(&apo_key()));
    assert!(!f.reg_key_exists(layout::REG_ROOT));
    // the device's own key is as it was apart from the mode list the install added
    let mut after = f.keys.get(&layout::fx_key(G1).to_lowercase()).cloned().unwrap();
    after.remove(&layout::mode_value(layout::SLOT_EFX).to_lowercase());
    assert_eq!(Some(after), before.map(|mut b| {
        b.insert(layout::fx_value(layout::SLOT_EFX).to_lowercase(), (layout::fx_value(layout::SLOT_EFX), RegValue::Str(DEVICE_FX.into())));
        b
    }));
    assert_eq!(f.restarts, 3, "two installs and the first uninstall");
}

#[test]
fn uninstall_puts_equalizer_apo_back_and_never_touches_its_keys() {
    let mut f = machine(&[G1]);
    eapo_child(&mut f, G1, DEVICE_FX, MS_FX);
    f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_MFX), layout::EAPO_POST_MIX_CLSID);
    let eapo_before = f.keys.get(&format!(r"{}\{G1}", layout::EAPO_CHILD_APOS).to_lowercase()).cloned();
    let mut o = opts(G1);
    o.slot = layout::SLOT_MFX;
    install_with(&mut f, &o).unwrap();
    uninstall_with(&mut f, G1, false).unwrap();
    assert_eq!(slot_of(&f, G1, layout::SLOT_MFX).as_deref(), Some(layout::EAPO_POST_MIX_CLSID));
    assert_eq!(f.keys.get(&format!(r"{}\{G1}", layout::EAPO_CHILD_APOS).to_lowercase()).cloned(), eapo_before);
}

#[test]
fn uninstall_leaves_a_slot_someone_else_wrote() {
    let mut f = machine(&[G1]);
    f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_EFX), DEVICE_FX);
    install_with(&mut f, &opts(G1)).unwrap();
    f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_EFX), layout::EAPO_POST_MIX_CLSID);
    uninstall_with(&mut f, G1, false).unwrap();
    assert_eq!(slot_of(&f, G1, layout::SLOT_EFX).as_deref(), Some(layout::EAPO_POST_MIX_CLSID));
    assert!(!f.reg_key_exists(&layout::device_key(G1)));
}

#[test]
fn uninstall_of_an_unknown_device_is_an_error() {
    let mut f = machine(&[G1]);
    assert!(matches!(uninstall_with(&mut f, G1, false), Err(SetupError::NotInstalled(_))));
}

#[test]
fn a_locked_device_key_has_its_ownership_taken_first() {
    let mut f = machine(&[G1]);
    f.locked_keys.insert(layout::fx_key(G1).to_lowercase());
    let r = install_with(&mut f, &opts(G1)).unwrap();
    assert!(r.took_ownership);
    assert_eq!(f.ownership_taken, vec![layout::fx_key(G1)]);
    // an open key costs nothing
    let mut f = machine(&[G1]);
    assert!(!install_with(&mut f, &opts(G1)).unwrap().took_ownership);
    assert!(f.ownership_taken.is_empty());
}

#[test]
fn uninstall_also_takes_ownership_when_it_must() {
    let mut f = machine(&[G1]);
    install_with(&mut f, &opts(G1)).unwrap();
    f.locked_keys.insert(layout::fx_key(G1).to_lowercase());
    uninstall_with(&mut f, G1, false).unwrap();
    assert_eq!(slot_of(&f, G1, layout::SLOT_EFX), None);
}

#[test]
fn bad_input_changes_nothing() {
    let mut f = machine(&[G1]);
    assert!(matches!(install_with(&mut f, &opts("{not-a-guid}")), Err(SetupError::BadGuid(_))));
    assert!(matches!(install_with(&mut f, &opts(r"{10a86aa6-7725-47b0-b578-3f9f92a8ecb8}\..")), Err(SetupError::BadGuid(_))));
    assert!(matches!(install_with(&mut f, &opts(G2)), Err(SetupError::DeviceNotFound(_))));
    let mut o = opts(G1);
    o.dll_source = PathBuf::from(r"C:\nowhere\x.dll");
    assert!(matches!(install_with(&mut f, &o), Err(SetupError::DllMissing(_))));
    let mut o = opts(G1);
    o.version = r"..\evil".into();
    assert!(install_with(&mut f, &o).is_err());
    assert!(!f.reg_key_exists(layout::REG_ROOT));
    assert_eq!(f.restarts, 0);
}

#[test]
fn the_restart_is_optional() {
    let mut f = machine(&[G1]);
    let mut o = opts(G1);
    o.restart_audio = false;
    assert!(!install_with(&mut f, &o).unwrap().restarted_audio);
    assert_eq!(f.restarts, 0);
}

#[test]
fn an_older_version_folder_goes_unless_it_is_in_use() {
    let mut f = machine(&[G1]);
    let root = layout::dll_root();
    f.add_file(&root.join("0.1.0").join(layout::DLL_NAME), b"old");
    f.add_file(&root.join("0.2.0").join(layout::DLL_NAME), b"older");
    f.pinned_dirs.insert(root.join("0.2.0"));
    let r = install_with(&mut f, &opts(G1)).unwrap();
    assert_eq!(r.removed_versions, vec!["0.1.0".to_string()]);
    assert_eq!(r.kept_versions, vec!["0.2.0".to_string()]);
    assert!(f.files.contains_key(&root.join("0.3.0").join(layout::DLL_NAME)));
    // next time it is not held, it is deleted
    f.pinned_dirs.clear();
    let r = install_with(&mut f, &opts(G1)).unwrap();
    assert_eq!(r.removed_versions, vec!["0.2.0".to_string()]);
    assert!(r.kept_versions.is_empty());
}

#[test]
fn the_same_version_held_by_audiodg_is_not_an_error_when_it_is_the_same_file() {
    let mut f = machine(&[G1]);
    install_with(&mut f, &opts(G1)).unwrap();
    f.pinned_dirs.insert(layout::dll_root().join("0.3.0"));
    install_with(&mut f, &opts(G1)).unwrap();
    // a different build under the same version number, held: cannot be installed
    f.add_file(Path::new(SRC), b"dll v2");
    assert!(matches!(install_with(&mut f, &opts(G1)), Err(SetupError::Io(_))));
}

#[test]
fn the_last_uninstall_removes_the_dll_folders_it_can() {
    let mut f = machine(&[G1]);
    install_with(&mut f, &opts(G1)).unwrap();
    uninstall_with(&mut f, G1, false).unwrap();
    assert!(f.list_subdirs(&layout::dll_root()).is_empty());
    // the data folder (tone, status) is the user's and stays
    assert!(f.dirs.contains(&layout::data_dir()));
}

#[test]
fn status_tells_what_is_installed_and_what_the_engine_says() {
    let mut f = machine(&[G1, G2]);
    f.set_str(&layout::fx_key(G1), &layout::fx_value(layout::SLOT_MFX), layout::EAPO_POST_MIX_CLSID);
    eapo_child(&mut f, G1, DEVICE_FX, MS_FX);
    let mut o = opts(G1);
    o.slot = layout::SLOT_MFX;
    install_with(&mut f, &o).unwrap();
    install_with(&mut f, &opts(G2)).unwrap();

    let good = status_file::StatusFile {
        version: "0.3.0".into(),
        state: status_file::State::Running,
        rate: 48000,
        channels: 2,
        chain: status_file::ChainState::Clsid(MS_FX.into()),
        tone: status_file::ToneState::Ok(10),
    };
    f.add_file(&layout::status_dir().join(format!("{G1}.txt")), status_file::to_text(&good).as_bytes());
    f.add_file(&layout::status_dir().join(format!("{G2}.txt")), b"garbage");
    // someone wrote over the slot of the second device
    f.set_str(&layout::fx_key(G2), &layout::fx_value(layout::SLOT_EFX), DEVICE_FX);

    let s = status_with(&f);
    assert!(s.registered && s.dll_present && s.protected_audiodg_disabled);
    assert_eq!(s.dll, Some(layout::dll_root().join("0.3.0").join(layout::DLL_NAME)));
    assert_eq!(s.devices.len(), 2);
    let d1 = s.devices.iter().find(|d| d.endpoint_guid == G1).unwrap();
    assert_eq!((d1.slot, d1.active, d1.chain.as_str()), (Some(layout::SLOT_MFX), true, MS_FX));
    assert_eq!(d1.original, layout::EAPO_POST_MIX_CLSID);
    assert_eq!(d1.engine.as_ref().unwrap(), &good);
    let d2 = s.devices.iter().find(|d| d.endpoint_guid == G2).unwrap();
    assert!(!d2.active);
    assert!(d2.engine.is_err());
}

#[test]
fn status_of_a_clean_machine_is_empty() {
    let s = status_with(&machine(&[G1]));
    assert!(!s.registered && !s.dll_present && !s.protected_audiodg_disabled);
    assert!(s.devices.is_empty() && s.dll.is_none());
}

#[test]
fn a_device_without_a_status_file_says_so() {
    let mut f = machine(&[G1]);
    install_with(&mut f, &opts(G1)).unwrap();
    assert!(status_with(&f).devices[0].engine.is_err());
}

#[test]
fn a_silent_engine_s_device_says_what_may_stand_in_its_way() {
    let mut f = machine(&[G1]);
    install_with(&mut f, &opts(G1)).unwrap();
    let fx = layout::fx_key(G1);
    let seen = |f: &Fake| (status_with(f).devices[0].effects_off, status_with(f).devices[0].driver_list);
    assert_eq!(seen(&f), (false, false));
    // an empty list is none
    f.reg_set(&fx, &layout::fx_value(14), RegValue::Multi(vec![String::new()])).unwrap();
    assert_eq!(seen(&f), (false, false));
    f.reg_set(&fx, &layout::fx_value(14), RegValue::Multi(vec![DEVICE_FX.to_string()])).unwrap();
    assert_eq!(seen(&f), (false, true));
    f.set_dword(&fx, layout::DISABLE_SYSFX, 1);
    assert_eq!(seen(&f), (true, true));
}
