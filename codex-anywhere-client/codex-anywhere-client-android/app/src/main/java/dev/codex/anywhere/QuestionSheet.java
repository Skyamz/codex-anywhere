package dev.codex.anywhere;

import android.app.Dialog;
import android.graphics.Color;
import android.graphics.drawable.ColorDrawable;
import android.view.*;
import android.view.inputmethod.InputMethodManager;
import android.widget.*;
import org.json.*;
import static dev.codex.anywhere.Link.obj;

/** Keep selection and submission separate. Only show a selection echoed by the host. */
final class QuestionSheet {
    final MainActivity a;
    final Dialog dialog;
    final LinearLayout panel;
    final ScrollView scroll;
    final TextView status;
    final Link origin;
    String rendered="";
    boolean ready;
    QuestionSheet(MainActivity owner){
        a=owner;origin=a.sync.link;
        a.getSystemService(InputMethodManager.class).hideSoftInputFromWindow(a.entry.getWindowToken(),0);
        dialog=new Dialog(a,android.R.style.Theme_Material_Light_Dialog_NoActionBar);
        panel=a.stack(false);panel.setBackground(a.bg(a.white,24,0));a.pad(panel,16,12);
        LinearLayout head=a.stack(true);head.addView(a.decoration("问题",26,a.green));a.gap(head,6);
        a.flex(head,a.text("待回答",15,a.ink,true));
        status=a.text("",12,a.gray,false);head.addView(status);a.gap(head,8);
        head.addView(a.icon("关闭",40,a.gray,a.pale,dialog::dismiss));panel.addView(head);
        scroll=new ScrollView(a);scroll.setVerticalScrollBarEnabled(true);
        panel.addView(scroll,-1,-2);
        dialog.setContentView(panel);Window w=dialog.getWindow();
        w.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));w.setGravity(Gravity.BOTTOM);w.setDimAmount(.32f);
        dialog.setOnDismissListener(d->{if(a.sheet==this)a.sheet=null;});
        a.sheet=this;dialog.show();
        w.setLayout(Math.min(a.getResources().getDisplayMetrics().widthPixels-a.dp(20),a.dp(560)),-2);
        WindowManager.LayoutParams params=w.getAttributes();params.y=a.dp(10);w.setAttributes(params);
        update();
    }
    void update(){
        JSONObject q=a.sync.state==null?null:a.sync.state.optJSONObject("question");
        if(q==null||origin!=a.sync.link){dialog.dismiss();return;}
        boolean active=a.sync.online&&!a.sync.busy&&!a.sync.paused;
        String message=active?"":a.sync.paused?"已暂停":a.sync.failures>1?"等待连接":"正在同步…";
        if(!message.contentEquals(status.getText()))status.setText(message);
        String current=q.toString();
        if(rendered.equals(current)&&ready==active)return;
        rendered=current;ready=active;
        int y=scroll.getScrollY();scroll.removeAllViews();
        while(panel.getChildCount()>2)panel.removeViewAt(2);
        LinearLayout body=a.stack(false);
        TextView prompt=a.text(Chat.str(q,"prompt"),17,a.ink,true);
        a.pad(prompt,2,12);prompt.setLineSpacing(a.dp(3),1.05f);body.addView(prompt,-1,-2);
        LinearLayout footer=a.stack(true);
        JSONArray items=q.optJSONArray("items");int buttons=0;
        if(items!=null)for(int i=0;i<items.length();i++){
            JSONObject it=items.optJSONObject(i);if(it==null)continue;
            final int index=i;boolean enabled=it.optBoolean("enabled"),selected=it.optBoolean("selected");
            String name=Chat.str(it,"name");
            if(it.optBoolean("option")){
                LinearLayout option=a.stack(true);a.pad(option,12,12);option.setMinimumHeight(a.dp(54));
                option.setBackground(a.bg(selected?0xffeff9f6:a.white,15,selected?a.green:a.line));
                option.addView(a.decoration(selected?"选中":"未选中",25,selected?a.green:0xffa2a9b0));a.gap(option,8);
                TextView text=a.text(name,16,selected?0xff006855:a.ink,selected);
                text.setLineSpacing(a.dp(3),1.04f);a.flex(option,text);
                option.setSelected(selected);
                if(!enabled)option.setAlpha(.45f);
                option.setOnClickListener(v->{if(!selected)send(q,index);});
                option.setEnabled(enabled&&active);body.addView(option,-1,-2);a.gap(body,9);
            }else{
                boolean primary=name.matches("提交|发送|继续|下一步|下一题|Submit|Send|Continue|Next");
                TextView button=a.pill(name,primary?a.white:a.ink,primary?a.ink:a.pale,()->send(q,index));
                button.setEnabled(enabled&&active);button.setAlpha(enabled&&active?1:.45f);
                button.setMinHeight(a.dp(46));a.pad(button,4,9);
                if(buttons++>0)a.gap(footer,8);a.flex(footer,button);
            }
        }
        String note=Chat.str(q,"note");
        if(!note.isEmpty()){
            TextView text=a.text("电脑端补充内容\n"+note,14,a.gray,false);
            a.pad(text,12,10);text.setTextIsSelectable(true);text.setBackground(a.bg(a.pale,12,0));body.addView(text,-1,-2);
        }
        scroll.addView(body,-1,-2);
        int width=Math.min(a.getResources().getDisplayMetrics().widthPixels-a.dp(52),a.dp(528));
        body.measure(View.MeasureSpec.makeMeasureSpec(width,View.MeasureSpec.EXACTLY),View.MeasureSpec.makeMeasureSpec(0,View.MeasureSpec.UNSPECIFIED));
        int available=a.getResources().getDisplayMetrics().heightPixels-a.dp(220);
        scroll.getLayoutParams().height=Math.min(body.getMeasuredHeight(),Math.max(a.dp(92),available));
        scroll.requestLayout();scroll.post(()->scroll.scrollTo(0,y));
        if(buttons>0){a.gap(panel,8);panel.addView(footer,-1,-2);}
    }
    void send(JSONObject q,int index){
        if(!ready||origin!=a.sync.link||a.sync.state==null||!q.toString().equals(a.sync.state.optString("question"))){
            update();return;
        }
        a.sync.action("answer",obj("value",index,"expected",q),r->{});
    }
}
