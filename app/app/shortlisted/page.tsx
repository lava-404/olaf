"use client";
import { JobTable } from "@/components/jobs";
import { Page } from "@/components/ui";
export default function Shortlisted() { return (<Page title="Shortlisted" sub="Roles you or olaf shortlisted. Open one to see why it matches, or tailor a resume."><JobTable shortlistedOnly /></Page>); }
