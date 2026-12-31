use qe_oms::Oms;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let command = std::env::args()
        .nth(1)
        .ok_or("usage: oms-admin migrate|recover")?;
    if !matches!(command.as_str(), "migrate" | "recover") {
        return Err("usage: oms-admin migrate|recover".into());
    }
    let url = std::env::var("QE_DATABASE_URL")?;
    let oms = Oms::connect(&url).await?;
    oms.migrate().await?;
    if command == "recover" {
        println!("Rebuilt {} order snapshots", oms.recover().await?);
    } else {
        println!("OMS migrations applied");
    }
    Ok(())
}
