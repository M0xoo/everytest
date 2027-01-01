package org.everytest.shop;

import android.app.Activity;
import android.graphics.ImageFormat;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.media.Image;
import android.media.ImageReader;
import android.os.Bundle;
import android.os.Handler;
import android.util.Log;
import android.util.Size;
import java.util.Collections;

/** Says which color is in the middle of what the camera sees. */
public class Sight extends Activity {
    private CameraDevice camera;
    private ImageReader reader;
    private String last;

    @Override
    protected void onResume() {
        super.onResume();
        try {
            CameraManager cameras = getSystemService(CameraManager.class);
            for (String id : cameras.getCameraIdList()) {
                CameraCharacteristics about = cameras.getCameraCharacteristics(id);
                if (about.get(CameraCharacteristics.LENS_FACING) != CameraCharacteristics.LENS_FACING_BACK) continue;
                StreamConfigurationMap sizes = about.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
                Size size = sizes.getOutputSizes(ImageFormat.YUV_420_888)[0];
                for (Size each : sizes.getOutputSizes(ImageFormat.YUV_420_888)) if (each.getWidth() < size.getWidth()) size = each;
                reader = ImageReader.newInstance(size.getWidth(), size.getHeight(), ImageFormat.YUV_420_888, 2);
                reader.setOnImageAvailableListener(this::look, new Handler());
                cameras.openCamera(id, new CameraDevice.StateCallback() {
                    @Override public void onOpened(CameraDevice opened) { camera = opened; watch(); }
                    @Override public void onDisconnected(CameraDevice gone) { gone.close(); }
                    @Override public void onError(CameraDevice gone, int code) { log("the camera has the error " + code); }
                }, new Handler());
                return;
            }
            log("there is no camera");
        } catch (Exception error) {
            log("the camera says " + error);
        }
    }

    @Override
    protected void onPause() {
        super.onPause();
        if (camera != null) camera.close();
        if (reader != null) reader.close();
    }

    @SuppressWarnings("deprecation")
    private void watch() {
        try {
            camera.createCaptureSession(Collections.singletonList(reader.getSurface()), new CameraCaptureSession.StateCallback() {
                @Override public void onConfigured(CameraCaptureSession session) {
                    try {
                        CaptureRequest.Builder request = camera.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
                        request.addTarget(reader.getSurface());
                        session.setRepeatingRequest(request.build(), null, new Handler());
                    } catch (Exception error) {
                        log("the camera says " + error);
                    }
                }
                @Override public void onConfigureFailed(CameraCaptureSession session) { log("the camera cannot be set up"); }
            }, new Handler());
        } catch (Exception error) {
            log("the camera says " + error);
        }
    }

    private void look(ImageReader from) {
        try (Image image = from.acquireLatestImage()) {
            if (image == null) return;
            int u = middle(image, 1) - 128;
            int v = middle(image, 2) - 128;
            String color = v > 40 && v > u ? "red" : u > 40 ? "blue" : "something else";
            if (!color.equals(last)) log("the camera sees " + color);
            last = color;
        }
    }

    private static int middle(Image image, int number) {
        Image.Plane plane = image.getPlanes()[number];
        int at = image.getHeight() / 4 * plane.getRowStride() + image.getWidth() / 4 * plane.getPixelStride();
        return plane.getBuffer().get(at) & 255;
    }

    private static void log(String text) {
        Log.i("shop", text);
    }
}
