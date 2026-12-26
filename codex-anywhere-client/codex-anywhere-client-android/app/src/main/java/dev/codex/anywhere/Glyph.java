package dev.codex.anywhere;
import android.content.Context;
import android.graphics.*;
import android.view.View;
final class Glyph extends View {
    final Paint pen=new Paint(Paint.ANTI_ALIAS_FLAG);
    String name;
    Glyph(Context c,String name,int color){
        super(c);setName(name);
        pen.setColor(color);pen.setStrokeWidth(2.25f);pen.setStyle(Paint.Style.STROKE);
        pen.setStrokeCap(Paint.Cap.ROUND);pen.setStrokeJoin(Paint.Join.ROUND);
    }
    void setName(String s){name=s;setContentDescription(s);invalidate();}
    protected void onDraw(Canvas c){
        c.scale(getWidth()/40f,getHeight()/40f);
        pen.setStyle(Paint.Style.STROKE);
        switch(name){
            case "切换对话":
                c.drawRoundRect(9,10,31,30,4,4,pen);c.drawLine(17,11,17,29,pen);
                c.drawLine(12,16,14,16,pen);c.drawLine(12,20,14,20,pen);break;
            case "关闭":c.drawLine(13,13,27,27,pen);c.drawLine(27,13,13,27,pen);break;
            case "保存图片":case "保存原图":case "下载":
                c.drawLine(20,9,20,24,pen);c.drawLine(13,18,20,25,pen);c.drawLine(27,18,20,25,pen);
                c.drawLine(10,30,30,30,pen);break;
            case "上一张":case "下一张":case "收起":case "展开":
                c.rotate(name.equals("上一张")?180:name.equals("收起")?90:name.equals("展开")?0:0,20,20);
                c.drawLine(17,12,25,20,pen);c.drawLine(25,20,17,28,pen);break;
            case "选中":case "未选中":
                c.drawCircle(20,20,14,pen);if(name.equals("选中")){pen.setStyle(Paint.Style.FILL);c.drawCircle(20,20,8,pen);}break;
            case "问题":
                c.drawRoundRect(5,6,35,32,10,10,pen);
                c.drawArc(15,12,25,21,190,245,false,pen);c.drawLine(21,21,20,23,pen);
                c.drawPoint(20,27,pen);break;
            case "命令":
                c.drawRoundRect(4,6,36,34,6,6,pen);c.drawLine(11,14,17,20,pen);c.drawLine(17,20,11,26,pen);c.drawLine(21,26,28,26,pen);break;
            case "已复制":
                Path tick=new Path();tick.moveTo(11,20);tick.lineTo(17,26);tick.lineTo(29,13);c.drawPath(tick,pen);break;
            case "复制":case "复制回复":
                c.scale(.64f,.64f,20,20);
                c.drawRoundRect(13,13,34,34,5,5,pen);Path back=new Path();back.moveTo(8,26);back.quadTo(5,26,5,22);back.lineTo(5,10);
                back.quadTo(5,5,10,5);back.lineTo(22,5);back.quadTo(26,5,26,8);c.drawPath(back,pen);break;
            case "闪电":
                Path bolt=new Path();bolt.moveTo(23,4);bolt.lineTo(7,23);bolt.lineTo(18,23);bolt.lineTo(16,36);bolt.lineTo(33,16);bolt.lineTo(22,16);bolt.close();pen.setStyle(Paint.Style.FILL);c.drawPath(bolt,pen);break;
            case "图片和截图":
                c.drawRoundRect(7,9,33,31,4,4,pen);c.drawCircle(15,16,2.3f,pen);
                c.drawLine(9,29,18,21,pen);c.drawLine(18,21,22,25,pen);c.drawLine(22,25,28,19,pen);c.drawLine(28,19,33,24,pen);break;
            case "文件":
                Path f=new Path();f.moveTo(10,7);f.lineTo(23,7);f.lineTo(30,14);f.lineTo(30,33);f.lineTo(10,33);f.close();
                f.moveTo(23,7);f.lineTo(23,14);f.lineTo(30,14);c.drawPath(f,pen);
                c.drawLine(15,20,25,20,pen);c.drawLine(15,25,22,25,pen);break;
            case "目标":
                c.drawArc(7,7,33,33,-15,300,false,pen);c.drawArc(13,13,27,27,-10,295,false,pen);
                c.drawLine(20,20,32,8,pen);c.drawLine(28,12,28,7,pen);c.drawLine(28,12,33,12,pen);break;
            case "计划":
                c.drawArc(12,10,28,26,53,254,false,pen);c.drawLine(15,24,16,28,pen);c.drawLine(25,24,24,28,pen);
                c.drawLine(16,28,24,28,pen);c.drawLine(18,32,22,32,pen);
                for(int i=0;i<5;i++){c.drawLine(6,18,8,18,pen);c.rotate(45,20,18);}break;
            case "绘图":
                Path curve=new Path();curve.moveTo(6,23);curve.cubicTo(21,0,37,6,15,25);curve.cubicTo(6,34,17,35,23,26);
                curve.cubicTo(32,14,24,36,34,27);c.drawPath(curve,pen);break;
            case "主机工具与插件":
                for(int a:new int[]{8,22})for(int b:new int[]{8,22})c.drawRoundRect(a,b,a+10,b+10,2,2,pen);break;
            case "添加": c.drawLine(12,20,28,20,pen);c.drawLine(20,12,20,28,pen);break;
            case "更多":pen.setStyle(Paint.Style.FILL);for(int i=12;i<=28;i+=8)c.drawCircle(i,20,1.9f,pen);break;
            case "中断":pen.setStyle(Paint.Style.FILL);c.drawRoundRect(13,13,27,27,3,3,pen);break;
            default:
                pen.setStyle(Paint.Style.STROKE);
                if("到底部".equals(name))c.rotate(180,20,20);
                c.drawLine(20,11,20,29,pen);Path p=new Path();p.moveTo(12,19);p.lineTo(20,11);p.lineTo(28,19);c.drawPath(p,pen);
        }
    }
}
