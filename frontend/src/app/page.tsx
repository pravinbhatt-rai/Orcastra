import ServiceStatus from "@/components/service-status";
import AuthPanel from "@/components/auth-panel";

const navigation = ["Overview", "Orders", "Market data", "Risk", "Replay"];

export default function Home() {
  return (
    <main className="shell">
      <aside className="sidebar">
        <div className="brand"><span className="brand-mark">Q</span><span>QUANT ENGINE</span></div>
        <nav aria-label="Main navigation">
          {navigation.map((item, index) => (
            <a className={index === 0 ? "nav-item active" : "nav-item disabled"} href={index === 0 ? "/" : undefined} aria-disabled={index !== 0} key={item}>
              <span className="nav-dot" />{item}
            </a>
          ))}
        </nav>
        <div className="sidebar-foot">FOUNDATION · PHASE 1</div>
      </aside>
      <section className="content">
        <header className="topbar"><span>CONTROL PLANE</span><span className="mode-pill">SIMULATION MODE</span></header>
        <div className="page-heading"><div><p className="eyebrow">SYSTEM OVERVIEW</p><h1>Service status</h1><p className="subtitle">Foundation services and configured runtime state.</p></div></div>
        <AuthPanel />
        <ServiceStatus />
        <footer>Live trading is unavailable in this foundation build.</footer>
      </section>
    </main>
  );
}
