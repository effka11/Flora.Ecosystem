import { DashboardShell } from "@/app/_dashboard/dashboard_shell";

export default function DashboardLayout({ children }: { children: React.ReactNode }) {
  return <DashboardShell>{children}</DashboardShell>;
}
