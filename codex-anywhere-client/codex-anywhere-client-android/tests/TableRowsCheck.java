package dev.codex.anywhere;
import java.util.Arrays;
public class TableRowsCheck {
    static void check(boolean ok){if(!ok)throw new AssertionError();}
    public static void main(String[] args){
        check(Arrays.equals(TableRows.split("| a\\|b | `x|y` | |"),new String[]{"a|b","`x|y`",""}));
        check(TableRows.starts(new String[]{"名称 | 内容",":--- | ---:"},0));
        check(!TableRows.starts(new String[]{"名称 | 内容","--- | --- | ---"},0));
        check(!TableRows.starts(new String[]{"A\tB | C","---|---"},0));
        check(!TableRows.starts(new String[]{"cargo test | more"},0));
        System.out.println("TableRows OK");
    }
}

