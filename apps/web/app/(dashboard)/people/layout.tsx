import type { ReactNode } from "react";
import { floraPageMetadata } from "@/lib/flora_document_title";

export const metadata = floraPageMetadata("Люди");

export default function PeopleLayout({ children }: { children: ReactNode }) {
  return children;
}
