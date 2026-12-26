import java.io.*;
import com.google.zxing.*;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeReader;

// Input is a mock pairing link and the grayscale client area of the Windows window.
class NativeQr {
    public static void main(String[] args) throws Exception {
        DataInputStream in=new DataInputStream(System.in);
        int w=in.readInt(), h=in.readInt();
        String expected=new String(in.readNBytes(in.readInt()),java.nio.charset.StandardCharsets.UTF_8);
        byte[] pixels=in.readNBytes(w*h);
        LuminanceSource source=new PlanarYUVLuminanceSource(pixels,w,h,0,0,w,h,false);
        Result result=new QRCodeReader().decode(new BinaryBitmap(new HybridBinarizer(source)));
        if(!expected.equals(result.getText()))throw new AssertionError("incorrect link");
        System.out.println("ZXing decoded native window and matched the complete mock link");
    }
}
