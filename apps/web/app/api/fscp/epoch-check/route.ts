import type { NextRequest } from "next/server";
import { proxyFscpEpochCheck } from "@/lib/flora_api_proxy";

export const dynamic = "force-dynamic";

export async function POST(request: NextRequest): Promise<Response> {
  return proxyFscpEpochCheck(request);
}
