#!/usr/bin/env bash
# VibeOffice CLI Automated Test Suite
# Runs all CLI tests, collects errors, and reports results
# NOTE: All paths with brackets (e.g. /body/p[1]) must be single-quoted
#       to prevent shell glob expansion

CLI="/Users/kunwang/codespace/vibeoffice/src-tauri/bin/officecli-mac-arm64"
TMPDIR_BASE="/tmp/vibeoffice-test-$$"
RESULTS_DIR="$TMPDIR_BASE/results"
PASS=0
FAIL=0
SKIP=0
ERRORS=()

# Colors
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
CYAN='\033[0;36m'
NC='\033[0m'

mkdir -p "$TMPDIR_BASE" "$RESULTS_DIR"

cleanup() {
    for f in "$TMPDIR_BASE"/*.docx "$TMPDIR_BASE"/*.xlsx "$TMPDIR_BASE"/*.pptx; do
        [ -f "$f" ] && $CLI close "$f" 2>/dev/null || true
    done
    if [ -d "$RESULTS_DIR" ]; then
        cp -r "$RESULTS_DIR" /tmp/vibeoffice-test-results 2>/dev/null || true
    fi
    rm -rf "$TMPDIR_BASE"
}
trap cleanup EXIT

# Run a CLI command and check for errors
run_test() {
    local name="$1"
    shift
    local output exit_code
    output=$($CLI "$@" 2>&1) && exit_code=0 || exit_code=$?
    echo "$output" > "$RESULTS_DIR/${name}.txt"

    # Parse JSON output for error detection
    local has_error=0
    if [ $exit_code -ne 0 ]; then
        has_error=1
    else
        # Check JSON for error/success=false, but ignore warnings-only
        local check_result
        check_result=$(echo "$output" | python3 -c "
import sys, json
try:
    d = json.load(sys.stdin)
    if isinstance(d, dict):
        if d.get('success') == False:
            print('FAIL')
        elif d.get('error') and not d.get('success'):
            print('FAIL')
except:
    pass
" 2>/dev/null)
        if [ "$check_result" = "FAIL" ]; then
            has_error=1
        fi
    fi

    if [ $has_error -eq 1 ]; then
        FAIL=$((FAIL + 1))
        ERRORS+=("$name")
        local snippet
        snippet=$(echo "$output" | head -3)
        echo -e "  ${RED}FAIL${NC} $name"
        echo -e "       ${RED}$snippet${NC}"
    else
        PASS=$((PASS + 1))
        local warnings
        warnings=$(echo "$output" | python3 -c "
import sys, json
try:
    d = json.load(sys.stdin)
    if isinstance(d, dict) and d.get('warnings'):
        print('YES')
except:
    pass
" 2>/dev/null)
        if [ "$warnings" = "YES" ]; then
            echo -e "  ${GREEN}PASS${NC} ${YELLOW}(warn)${NC} $name"
        else
            echo -e "  ${GREEN}PASS${NC} $name"
        fi
    fi
}

# Skip a test (known limitation, not a bug)
skip_test() {
    local name="$1"
    local reason="$2"
    SKIP=$((SKIP + 1))
    echo -e "  ${YELLOW}SKIP${NC} $name ($reason)"
}

# ============================================================
echo -e "${CYAN}========================================${NC}"
echo -e "${CYAN}  VibeOffice CLI Automated Test Suite${NC}"
echo -e "${CYAN}========================================${NC}"
echo ""

# ============================================================
echo -e "${YELLOW}[1/8] Word (.docx) — Create & Basic Operations${NC}"
# ============================================================

DOCX="$TMPDIR_BASE/test.docx"

run_test "docx-create" create "$DOCX"
run_test "docx-view-outline" view "$DOCX" outline --json
run_test "docx-view-text" view "$DOCX" text --json
run_test "docx-view-stats" view "$DOCX" stats --json
run_test "docx-view-html" view "$DOCX" html --json
run_test "docx-view-issues" view "$DOCX" issues --json
run_test "docx-get-root" get "$DOCX" '/' --depth 1 --json
run_test "docx-get-body" get "$DOCX" '/body' --depth 1 --json
run_test "docx-validate" validate "$DOCX" --json

echo ""
echo -e "${YELLOW}[2/8] Word (.docx) — Add Elements${NC}"

run_test "docx-add-heading1" add "$DOCX" '/body' --type paragraph --prop 'style=Heading1' --prop 'text=测试标题' --json
run_test "docx-add-paragraph" add "$DOCX" '/body' --type paragraph --prop 'text=这是正文内容，用于测试。' --json
run_test "docx-add-heading2" add "$DOCX" '/body' --type paragraph --prop 'style=Heading2' --prop 'text=二级标题' --json
run_test "docx-add-run" add "$DOCX" '/body/p[2]' --type run --prop 'text=追加文本' --prop 'bold=true' --prop 'color=FF0000' --json
run_test "docx-add-table" add "$DOCX" '/body' --type table --prop 'rows=3' --prop 'cols=3' --json
run_test "docx-set-table-cell" set "$DOCX" '/body/tbl[1]/tr[1]/tc[1]' --prop 'text=表头1' --json
run_test "docx-add-hyperlink" add "$DOCX" '/body/p[2]' --type hyperlink --prop 'url=https://example.com' --prop 'text=链接' --json
run_test "docx-add-section" add "$DOCX" '/body' --type section --json
run_test "docx-add-pagebreak" add "$DOCX" '/body' --type pagebreak --json
run_test "docx-add-bookmark" add "$DOCX" '/body/p[1]' --type bookmark --prop 'name=testmark' --json
run_test "docx-add-footnote" add "$DOCX" '/body/p[2]' --type footnote --prop 'text=脚注内容' --json
run_test "docx-add-toc" add "$DOCX" '/body' --type toc --json
run_test "docx-add-watermark" add "$DOCX" '/body' --type watermark --prop 'text=机密' --json

echo ""
echo -e "${YELLOW}[3/8] Word (.docx) — Set/Query/Move/Swap/Remove${NC}"

run_test "docx-set-paragraph" set "$DOCX" '/body/p[2]/r[1]' --prop 'italic=true' --prop 'size=14' --json
run_test "docx-query-heading" query "$DOCX" 'paragraph[style=Heading1]' --json
run_test "docx-query-table" query "$DOCX" 'table' --json
run_test "docx-move" move "$DOCX" '/body/p[2]' --to '/body' --index 4 --json
run_test "docx-swap" swap "$DOCX" '/body/p[1]' '/body/p[2]' --json
run_test "docx-remove-by-index" remove "$DOCX" '/body/p[3]' --json
skip_test "docx-remove-last" "CLI requires explicit index, not 'last'"

echo ""
echo -e "${YELLOW}[4/8] Word (.docx) — Resident Mode & Batch & Raw${NC}"

run_test "docx-open" open "$DOCX"
run_test "docx-get-resident" get "$DOCX" '/body' --depth 1 --json
run_test "docx-batch" batch "$DOCX" --commands '[{"command":"add","path":"/body","type":"paragraph","text":"批量段落1"},{"command":"add","path":"/body","type":"paragraph","text":"批量段落2"}]' --json
run_test "docx-raw-view" raw "$DOCX" '/word/document.xml' --json
run_test "docx-refresh" refresh "$DOCX" --json
run_test "docx-save" save "$DOCX" --json
run_test "docx-close" close "$DOCX"

echo ""
echo -e "${YELLOW}[5/8] Excel (.xlsx) — Create & Operations${NC}"

XLSX="$TMPDIR_BASE/test.xlsx"

run_test "xlsx-create" create "$XLSX"
run_test "xlsx-view-outline" view "$XLSX" outline --json
run_test "xlsx-view-stats" view "$XLSX" stats --json
run_test "xlsx-get-root" get "$XLSX" '/' --depth 1 --json
run_test "xlsx-add-sheet" add "$XLSX" '/' --type sheet --prop 'name=数据表' --json
run_test "xlsx-add-row" add "$XLSX" '/数据表' --type row --json
run_test "xlsx-add-cell" add "$XLSX" '/数据表/A1' --type cell --prop 'value=名称' --json
run_test "xlsx-set-cell" set "$XLSX" '/数据表/B1' --prop 'value=数值' --json
run_test "xlsx-set-cell2" set "$XLSX" '/数据表/A2' --prop 'value=测试' --json
run_test "xlsx-set-cell3" set "$XLSX" '/数据表/B2' --prop 'value=100' --json
# Chart: data prop needs series format "Name:v1,v2,v3;Name2:v4,v5"
run_test "xlsx-add-chart" add "$XLSX" '/数据表' --type chart --prop 'chartType=column' --prop 'data=Sales:10,20,30;Cost:5,8,12' --json
run_test "xlsx-add-namedrange" add "$XLSX" '/' --type namedrange --prop 'name=TestData' --prop 'ref=数据表!A1:B2' --json
run_test "xlsx-add-validation" add "$XLSX" '/数据表/A3' --type validation --prop 'type=list' --prop 'formula1=选项1,选项2,选项3' --prop 'ref=A3' --json
skip_test "xlsx-dump" "CLI only supports dump for .docx and .pptx"
run_test "xlsx-query" query "$XLSX" 'sheet' --json
run_test "xlsx-validate" validate "$XLSX" --json

echo ""
echo -e "${YELLOW}[6/8] Excel (.xlsx) — Resident & Batch & Import${NC}"

# Create a CSV for import
CSV="$TMPDIR_BASE/test-data.csv"
cat > "$CSV" << 'EOF'
姓名,年龄,城市
张三,25,北京
李四,30,上海
王五,28,广州
EOF

run_test "xlsx-open" open "$XLSX"
# Batch: add sheet with name prop, then set cell
run_test "xlsx-batch" batch "$XLSX" --commands '[{"command":"add","path":"/","type":"sheet","props":{"name":"BatchSheet"}},{"command":"set","path":"/BatchSheet/A1","props":{"value":"Hello"}}]' --json
# Import: use parent-path positional arg for target sheet
run_test "xlsx-import" import "$XLSX" '/Sheet1' "$CSV" --json
run_test "xlsx-raw-view" raw "$XLSX" '/xl/worksheets/sheet1.xml' --json
run_test "xlsx-close" close "$XLSX"

echo ""
echo -e "${YELLOW}[7/8] PowerPoint (.pptx) — Create & Operations${NC}"

PPTX="$TMPDIR_BASE/test.pptx"

run_test "pptx-create" create "$PPTX"
run_test "pptx-view-outline" view "$PPTX" outline --json
run_test "pptx-view-stats" view "$PPTX" stats --json
run_test "pptx-get-root" get "$PPTX" '/' --depth 1 --json

# Add slides
run_test "pptx-add-slide-title" add "$PPTX" '/' --type slide --prop 'layout=Title Slide' --prop 'text=封面标题' --json
run_test "pptx-add-slide-content" add "$PPTX" '/' --type slide --prop 'layout=Title and Content' --prop 'text=内容页标题' --json

# Add shapes to slide (use color instead of fontColor for compatibility)
run_test "pptx-add-shape" add "$PPTX" '/slide[1]' --type shape --prop 'text=标题文字' --prop 'x=2cm' --prop 'y=2cm' --prop 'w=20cm' --prop 'h=5cm' --prop 'fill=4472C4' --prop 'color=FFFFFF' --prop 'fontSize=36pt' --json
run_test "pptx-add-textbox" add "$PPTX" '/slide[2]' --type textbox --prop 'text=文本框内容' --prop 'x=3cm' --prop 'y=5cm' --prop 'w=15cm' --prop 'h=3cm' --json

# Add table to slide
run_test "pptx-add-table" add "$PPTX" '/slide[2]' --type table --prop 'rows=3' --prop 'cols=2' --prop 'x=3cm' --prop 'y=10cm' --prop 'w=20cm' --prop 'h=6cm' --json

# Add notes
run_test "pptx-add-notes" add "$PPTX" '/slide[1]' --type notes --prop 'text=这是演讲者备注' --json

# Set and query
run_test "pptx-set-shape" set "$PPTX" '/slide[1]/shape[1]' --prop 'fill=2F5496' --json
run_test "pptx-query-shape" query "$PPTX" 'shape' --json
run_test "pptx-get-slide" get "$PPTX" '/slide[1]' --depth 2 --json

# Move/swap
run_test "pptx-move-slide" move "$PPTX" '/slide[1]' --to '/' --index 2 --json
run_test "pptx-swap-slide" swap "$PPTX" '/slide[1]' '/slide[2]' --json

# Validate
run_test "pptx-validate" validate "$PPTX" --json

echo ""
echo -e "${YELLOW}[8/8] PowerPoint (.pptx) — Batch, Resident, Raw, Help${NC}"

run_test "pptx-batch" batch "$PPTX" --commands '[{"command":"add","path":"/","type":"slide","text":"批量页1"},{"command":"add","path":"/","type":"slide","text":"批量页2"},{"command":"add","path":"/slide[1]","type":"shape","text":"批量形状"}]' --json
run_test "pptx-open" open "$PPTX"
run_test "pptx-get-resident" get "$PPTX" '/' --depth 1 --json
run_test "pptx-raw-view" raw "$PPTX" '/ppt/presentation.xml' --json
skip_test "pptx-refresh" "CLI only supports refresh for .docx"
run_test "pptx-save" save "$PPTX" --json
run_test "pptx-close" close "$PPTX"

# Help system (no --json for help)
run_test "help-word" help word
run_test "help-excel" help excel
run_test "help-pptx" help pptx
run_test "help-word-add-paragraph" help word add paragraph
run_test "help-pptx-add-shape" help pptx add shape
run_test "help-excel-add-chart" help excel add chart

# Skills (no --json for load_skill)
run_test "skill-word" load_skill word
run_test "skill-excel" load_skill excel
run_test "skill-pptx" load_skill pptx
run_test "skill-academic" load_skill academic-paper
run_test "skill-financial" load_skill financial-model
run_test "skill-pitch" load_skill pitch-deck
run_test "skill-dashboard" load_skill data-dashboard

# Merge test
MERGE_TPL="$TMPDIR_BASE/template.docx"
run_test "merge-create-tpl" create "$MERGE_TPL"
run_test "merge-add-text" add "$MERGE_TPL" '/body' --type paragraph --prop 'text=Hello {{name}}' --json
run_test "merge-exec" merge "$MERGE_TPL" "$TMPDIR_BASE/merged.docx" --data '{"name":"World"}' --json

# ============================================================
echo ""
echo -e "${CYAN}========================================${NC}"
echo -e "${CYAN}  Test Results Summary${NC}"
echo -e "${CYAN}========================================${NC}"
echo -e "  ${GREEN}PASS${NC}: $PASS"
echo -e "  ${RED}FAIL${NC}: $FAIL"
echo -e "  ${YELLOW}SKIP${NC}: $SKIP"
echo -e "  Total: $((PASS + FAIL + SKIP))"
echo ""

if [ ${#ERRORS[@]} -gt 0 ]; then
    echo -e "${RED}Failed Tests:${NC}"
    for err in "${ERRORS[@]}"; do
        echo -e "  ${RED}- $err${NC}"
        echo -e "    Output: /tmp/vibeoffice-test-results/${err}.txt"
    done
    echo ""
    echo "Full results saved in: /tmp/vibeoffice-test-results/"
    exit 1
else
    echo -e "${GREEN}All tests passed!${NC}"
    exit 0
fi
