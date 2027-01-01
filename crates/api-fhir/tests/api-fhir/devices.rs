//! What a patient has in or on them.

use openrunic_database::{
    Filter,
    tables::{care::Device, registration::Patient},
};
use serde_json::json;

use crate::support::{demo, get, ids};

/// Whoever made a device names its number, and the practice calls in the people who have one. Somebody who is
/// not found is not called, and somebody who is found by mistake is called for nothing.
#[tokio::test]
async fn a_recall_finds_whoever_has_the_device_and_nobody_else() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient: Patient = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let implant = async |number: &str, lot: &str| {
        let row = json!({
            "patientId": patient.id,
            "status": "ACTIVE",
            "typeText": "Demonstration pacemaker",
            "deviceIdentifier": number,
            "udiCarrierHrf": format!("(01){number}(17)261120(10){lot}"),
            "lotNumber": lot,
        });
        demo.insert::<Device>(&row).await.unwrap().id.to_string()
    };
    // The lot of the second one has the number of the first, so that number was scanned there as well.
    let recalled = implant("00000000000017", "DEMO-7").await;
    implant("00000000000024", "00000000000017").await;

    let read = get(&clinician, &format!("/fhir/Device/{recalled}")).await;
    let expected = json!([{
        "deviceIdentifier": "00000000000017",
        "carrierHRF": "(01)00000000000017(17)261120(10)DEMO-7",
    }]);
    assert_eq!(read["udiCarrier"], expected);

    let agency = "http://hl7.org/fhir/NamingSystem";
    for (identifier, is_found) in [
        ("00000000000017", true),
        ("|00000000000017", true),
        (&format!("{agency}/gs1-di|00000000000017"), true),
        (&format!("{agency}/hibcc-dI|00000000000017"), true),
        (&format!("{agency}/iccbba-other-di|00000000000017"), true),
        (&format!("{agency}/iccbba-blood-di|00000000000017"), true),
        ("urn:example:storeroom|00000000000017", false),
        ("0000000000001", false),
        ("DEMO-7", false),
        ("(01)00000000000017(17)261120(10)DEMO-7", false),
        ("00000000000031", false),
    ] {
        let page = get(&clinician, &format!("/fhir/Device?identifier={identifier}")).await;
        let expected = if is_found {
            vec![recalled.clone()]
        } else {
            Vec::new()
        };
        assert_eq!(ids(&page), expected, "{identifier}");
    }
}
