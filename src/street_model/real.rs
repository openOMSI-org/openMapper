#[test]
#[ignore]
fn model_of_a_real_area() {
    let (Ok(i), Ok(o)) = (std::env::var("OPENMAPPER_MODEL_IN"), std::env::var("OPENMAPPER_MODEL_OUT")) else { return };
    let out = super::model_json(&std::fs::read_to_string(i).unwrap()).unwrap();
    std::fs::write(o, out).unwrap();
}
