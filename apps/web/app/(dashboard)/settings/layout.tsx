import type { ReactNode } from "react";
import { floraPageMetadata } from "@/lib/flora_document_title";

export const metadata = floraPageMetadata("Настройки");

export default function SettingsLayout({ children }: { children: ReactNode }) {
  return children;
}
