#!/usr/bin/env python3

"""Report the open pull requests of thimslugga/buu, grouped by first assignee.

Downloads the open pull requests and prints each one with its author, its open date and
its last update date. Set GITHUB_TOKEN for authenticated requests.
"""

from collections import defaultdict
from datetime import datetime
from datetime import UTC
import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request

# GitHub API configuration
REPO_OWNER = "thimslugga"
REPO_NAME = "buu"
GITHUB_TOKEN = os.getenv("GITHUB_TOKEN")
GITHUB_API_BASE = "https://api.github.com"
REQUEST_TIMEOUT_SECONDS = 30


def make_github_request(url, params=None):
    """Make a request to GitHub API with proper headers and pagination support."""
    if params:
        url_parts = list(urllib.parse.urlparse(url))
        query = dict(urllib.parse.parse_qsl(url_parts[4]))
        query.update(params)
        url_parts[4] = urllib.parse.urlencode(query)
        url = urllib.parse.urlunparse(url_parts)

    req = urllib.request.Request(url)  # noqa: S310  # the URL starts with GITHUB_API_BASE, which is https
    req.add_header("Accept", "application/vnd.github.v3+json")
    req.add_header("User-Agent", "github-pr-status")

    if GITHUB_TOKEN:
        req.add_header("Authorization", f"token {GITHUB_TOKEN}")

    # HTTPError is a kind of URLError, so its handler comes first.
    try:
        return urllib.request.urlopen(req, timeout=REQUEST_TIMEOUT_SECONDS)  # noqa: S310  # the same https URL
    except urllib.error.HTTPError as e:
        print(f"HTTP error {e.code} for {url}: {e.reason}")
    except urllib.error.URLError as e:
        print(f"Error making request to {url}: {e}")
    return None


def fetch_all_prs():
    """Fetch all PRs from the repository using pagination.

    Returns:
        The open PRs, or `None` when the first request failed.
    """
    prs = []
    page = 1
    per_page = 100

    print("Fetching PRs from GitHub API...")

    while True:
        url = f"{GITHUB_API_BASE}/repos/{REPO_OWNER}/{REPO_NAME}/pulls"
        params = {
            "state": "open",
            "sort": "updated",
            "direction": "desc",
            "per_page": per_page,
            "page": page,
        }

        response = make_github_request(url, params)
        if not response:
            if page == 1:
                return None
            break

        try:
            data = response.read().decode("utf-8")
            page_prs = json.loads(data)
        except (json.JSONDecodeError, UnicodeDecodeError) as e:
            print(f"Error parsing response: {e}")
            break

        if not page_prs:
            break

        prs.extend(page_prs)
        print(f"Fetched page {page}: {len(page_prs)} PRs (Total: {len(prs)})")

        # Check if we have more pages
        link_header = response.getheader("Link", "")
        if 'rel="next"' not in link_header:
            break

        page += 1

    print(f"Total PRs fetched: {len(prs)}")
    return prs


def format_date_as_days_ago(date_string):
    """Format ISO date string as 'X days ago'."""
    if not date_string:
        return "N/A days ago"

    try:
        dt = datetime.fromisoformat(date_string)
    except ValueError:
        return "N/A days ago"
    days_diff = (datetime.now(UTC) - dt.astimezone(UTC)).days

    if days_diff == 0:
        return "today"
    if days_diff == 1:
        return "1 day ago"
    return f"{days_diff} days ago"


def get_first_assignee(pr):
    """Get the first assignee from a PR, or return 'Unassigned' if none."""
    assignees = pr.get("assignees", [])
    if assignees:
        return assignees[0].get("login", "Unknown")
    return "Unassigned"


def get_pr_status(pr):
    """Determine if PR is draft or ready for review."""
    if pr.get("draft", False):
        return "Draft"
    return "Ready"


def analyze_prs(prs):
    """Group PRs by first assignee and organize the data."""
    grouped_prs = defaultdict(list)

    for pr in prs:
        assignee = get_first_assignee(pr)

        pr_info = {
            "number": pr["number"],
            "title": pr["title"],
            "status": get_pr_status(pr),
            "state": pr["state"],
            "created_at": format_date_as_days_ago(pr["created_at"]),
            "updated_at": format_date_as_days_ago(pr["updated_at"]),
            "updated_at_raw": pr["updated_at"],
            "url": pr["html_url"],
            "author": pr["user"]["login"],
        }

        grouped_prs[assignee].append(pr_info)

    # Sort PRs within each group by update date (newest first)
    for assignee in grouped_prs:
        grouped_prs[assignee].sort(key=lambda x: x["updated_at_raw"], reverse=True)

    return dict(grouped_prs)


def print_pr_report(grouped_prs):
    """Print formatted report of PRs grouped by assignee."""
    print(f"OPEN PR REPORT FOR {REPO_OWNER}/{REPO_NAME}")
    print()

    # Sort assignees alphabetically, but put 'Unassigned' last
    assignees = sorted(grouped_prs.keys())
    if "Unassigned" in assignees:
        assignees.remove("Unassigned")
        assignees.append("Unassigned")

    total_prs = sum(len(prs) for prs in grouped_prs.values())
    print(f"Total Open PRs: {total_prs}")
    print()

    for assignee in assignees:
        prs = grouped_prs[assignee]
        assignee_display = f"@{assignee}" if assignee != "Unassigned" else assignee
        print(f"assigned to {assignee_display} ({len(prs)} PRs):")

        for pr in prs:
            print(
                f"- {pr['author']}: [{pr['title']}]({pr['url']}) "
                f"opened:{pr['created_at']} updated:{pr['updated_at']}"
            )

        print()


def main():
    """Main function to orchestrate the PR analysis."""
    print("GitHub PR Analyzer")
    print("==================")

    if not GITHUB_TOKEN:
        print("⚠️  Warning: GITHUB_TOKEN not set. You may hit rate limits.")
        print("   Set GITHUB_TOKEN environment variable for authenticated requests.")
        print()

    # Fetch all PRs
    prs = fetch_all_prs()

    if prs is None:
        print("❌ Failed to fetch PRs. Please check your connection and try again.")
        sys.exit(1)

    # Analyze and group PRs
    grouped_prs = analyze_prs(prs)

    # Print report
    print_pr_report(grouped_prs)


if __name__ == "__main__":
    main()
