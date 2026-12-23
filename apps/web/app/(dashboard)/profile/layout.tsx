import type { ReactNode } from "react";
import { floraPageMetadata } from "@/lib/flora_document_title";

export const metadata = floraPageMetadata("Профиль");

export default function ProfileLayout({ children }: { children: ReactNode }) {
  return children;
}
