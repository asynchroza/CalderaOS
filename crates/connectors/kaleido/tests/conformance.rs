use caldera_kaleido::fake::FakeKaleido;
use caldera_kaleido::KaleidoM2Lite;
use caldera_machine::Machine;

#[test]
fn passes_the_connector_suite() {
    let fake = FakeKaleido::new(1.0);
    caldera_machine::conformance::run(fake.connector(), &fake, &KaleidoM2Lite.descriptor().controls);
}
