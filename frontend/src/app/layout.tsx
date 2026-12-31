import type { Metadata } from "next";
import "./styles.css";

export const metadata: Metadata = {
  title: "Quant Execution Engine",
  description: "Execution infrastructure service status",
};

export default function RootLayout({ children }: Readonly<{ children: React.ReactNode }>) {
  return (
    <html lang="en">
      <body>{children}</body>
    </html>
  );
}
